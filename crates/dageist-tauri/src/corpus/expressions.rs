//! The documents of expressions: each entry that stands in an expression, in each context and
//! after each kind of value it stands after, and each root of an expression.

use dageist_editor::document::{checked_expression, column_root};
use std::collections::{BTreeMap, HashMap, HashSet};

use dageist_catalog::Applies;
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_editor::allowed::{self, After, InsertionPoint};
use dageist_editor::document::Document;
use dageist_engine_contract::{Expression, Location, Root, Segment, Value};

use super::Case;
use super::documents::{
    CorpusRoot, call, column, filled, host_in, root_of, with_method, with_root,
};
use super::grid::{Cell, Grid};
use super::parameters::{given_parameters, with_all_parameters};
use super::reach::{Route, reach};
use super::source::{LIST, VALUE, column_of};

/// The class of dtype of what a call follows, where it follows a value.
fn class_of(after: After) -> Representative {
    match after {
        After::Value { dtype, .. } => dtype,
        After::Root | After::Condition(_) => Representative::Int64,
    }
}

/// What the corpus plans from: the engine's offers, and the classes and shapes each context
/// reaches.
pub(super) struct Planner<'a> {
    pub grid: &'a Grid,
    reached: BTreeMap<usize, HashMap<(Representative, ResultLength), Route>>,
}

impl<'a> Planner<'a> {
    pub(super) fn new(grid: &'a Grid) -> Self {
        Self {
            grid,
            reached: BTreeMap::new(),
        }
    }

    /// The classes and shapes an expression in the `context`th context can be brought to.
    pub(super) fn reach(
        &mut self,
        context: usize,
    ) -> &HashMap<(Representative, ResultLength), Route> {
        let grid = self.grid;
        self.reached
            .entry(context)
            .or_insert_with(|| reach(grid, grid.contexts[context]))
    }

    /// The document that holds the expression of `route` in `context`, and its location.
    pub(super) fn expression_from(&self, context: Context, route: &Route) -> (Document, Location) {
        let hosted = host_in(context, route.root);
        let root = root_of(context.outer(), route.root);
        let mut document = with_root(&hosted.document, &hosted.at, &root);
        for (at, (id, follows)) in route.methods.iter().enumerate() {
            document = with_method(
                &document,
                &hosted.at,
                at,
                id,
                &InsertionPoint::new(context, *follows),
                class_of(*follows),
            );
        }
        (document, hosted.at)
    }

    /// The contexts and classes, in the order of the grid, where the engine allows the entry
    /// numbered `entry` after a value of `result_length` that an expression can be brought to:
    /// first those where an expression may end at it, then the others, at most `most` of each.
    pub(super) fn insertion_points(
        &mut self,
        entry: usize,
        result_length: ResultLength,
        most: usize,
    ) -> Vec<(usize, Representative)> {
        let mut ending = Vec::new();
        let mut other = Vec::new();
        for context in 0..self.grid.contexts.len() {
            for class in Representative::ALL {
                let after = self.grid.after_at(After::Value {
                    dtype: class,
                    result_length,
                });
                let Cell::Allowed { ends, .. } = self.grid.cell(context, after, entry) else {
                    continue;
                };
                if !self.reach(context).contains_key(&(class, result_length)) {
                    continue;
                }
                let list = if ends { &mut ending } else { &mut other };
                if list.len() < most {
                    list.push((context, class));
                }
            }
        }
        ending.extend(other);
        ending
    }
}

/// How a context is written in a name.
fn context_words(context: Context) -> String {
    context.name()
}

/// The document where the function `id` is the root of the expression in the `context`th context.
fn function_root_case(planner: &Planner<'_>, id: &'static str, context: usize) -> Case {
    let found = planner.grid.contexts[context];
    let hosted = host_in(found, Representative::Int64);
    let document = with_root(&hosted.document, &hosted.at, &CorpusRoot::Function(id));
    Case {
        name: format!(
            "{id} is the root of an expression in {}",
            context_words(found)
        ),
        document: filled(&document),
    }
}

/// The first context in which the engine allows the entry numbered `entry` as the root of an
/// expression.
fn first_root_context(grid: &Grid, entry: usize) -> Option<usize> {
    let root = grid.after_at(After::Root);
    (0..grid.contexts.len())
        .find(|context| matches!(grid.cell(*context, root, entry), Cell::Allowed { .. }))
}

/// How many contexts and classes a method is tried in, of each of the two kinds, before the walk
/// is taken to disagree with the tables everywhere.
const INSERTION_POINTS_TRIED: usize = 8;

/// How many methods an expression of the corpus has at most besides the one it is made for.
const MOST_METHODS: usize = 7;

/// What an expression of methods was made of: its context, the class of its root column, and each
/// method with what it follows.
struct Made {
    context: usize,
    root: Representative,
    methods: Vec<(&'static str, After)>,
}

/// Which methods the walk says may stand where an expression puts them, by the entry and the
/// shape of the value it follows.
type Covered = HashSet<(&'static str, ResultLength)>;

/// What the documents hold so far: the methods that the walk allows at a shape of value, and the
/// parameters given to each entry.
#[derive(Default)]
pub(super) struct Coverage {
    pub methods: Covered,
    pub parameters: HashSet<(&'static str, &'static str)>,
}

/// Whether `entry` must be given something, as an expression or any other argument.
fn needs_arguments(entry: &dageist_catalog::Entry) -> bool {
    entry.parameters().iter().any(|parameter| {
        parameter.default() == dageist_catalog::ParameterDefault::Required || parameter.is_needed()
    })
}

/// The shape of what a call follows, where it follows a value.
fn result_length_of(after: After) -> Option<ResultLength> {
    match after {
        After::Value { result_length, .. } => Some(result_length),
        After::Root | After::Condition(_) => None,
    }
}

/// The expression that holds the method `target` after a value of `class` and `result_length` in
/// the `context`th context, and as many methods after it as the engine allows and no expression has
/// held yet, up to [`MOST_METHODS`].
fn long_expression(
    planner: &mut Planner<'_>,
    covered: &Covered,
    target: usize,
    context: usize,
    class: Representative,
    result_length: ResultLength,
) -> Made {
    let route = planner.reach(context)[&(class, result_length)].clone();
    let mut methods = route.methods.clone();
    let mut after = After::Value {
        dtype: class,
        result_length,
    };
    let mut next = Some(target);
    let mut added = 0;
    let mut tried: HashSet<usize> = HashSet::new();
    while let Some(entry) = next.take() {
        let id = planner.grid.entries[entry].id().as_str();
        methods.push((id, after));
        added += 1;
        tried.insert(entry);
        let here = planner.grid.after_at(after);
        let Cell::Allowed {
            class: Some(gives_class),
            result_length: gives_result_length,
            ..
        } = planner.grid.cell(context, here, entry)
        else {
            break;
        };
        after = After::Value {
            dtype: gives_class,
            result_length: gives_result_length,
        };
        if added > MOST_METHODS {
            break;
        }
        // The values of a column that holds the lists of a `list.diff` are not read by Polars'
        // streaming engine once a method takes a value out of the `List` of each row, on the
        // all-null columns the corpus runs on, though the walk allows it: any reduction of
        // them panics at the check of the dtype of its values, or at an `Option::unwrap` (a
        // Polars bug candidate, #292). The expression ends at that method.
        if methods
            .iter()
            .any(|(method, _)| *method == "Expr.list.diff")
            && !gives_class.name().starts_with("List")
            && !gives_class.name().starts_with("Array")
        {
            break;
        }
        // The next method: the first the engine allows here that no expression holds yet.
        let at = planner.grid.after_at(after);
        next = (0..planner.grid.entries.len()).find(|candidate| {
            let held = planner.grid.entries[*candidate];
            held.applies() == Applies::Expression
                && !tried.contains(candidate)
                && !needs_arguments(held)
                && !covered.contains(&(held.id().as_str(), gives_result_length))
                && matches!(
                    planner.grid.cell(context, at, *candidate),
                    Cell::Allowed { class: Some(_), .. }
                )
        });
    }
    Made {
        context,
        root: route.root,
        methods,
    }
}

/// The document of `made`.
fn made_document(planner: &Planner<'_>, made: &Made) -> (Document, Location) {
    let context = planner.grid.contexts[made.context];
    planner.expression_from(
        context,
        &Route {
            root: made.root,
            methods: made.methods.clone(),
        },
    )
}

/// The documents of every entry that stands in an expression: each method after each shape of
/// value that the engine allows it after and an expression can be brought to, in expressions that
/// hold as many methods as they can; each function as the root of an expression.
pub(super) fn entry_cases(
    planner: &mut Planner<'_>,
    only: Option<&str>,
    coverage: &mut Coverage,
) -> (Vec<Case>, Vec<Case>) {
    let mut cases = Vec::new();
    let mut functions = Vec::new();
    let mut attempted: Covered = HashSet::new();
    let entries = planner.grid.entries.clone();
    for (number, entry) in entries.iter().enumerate() {
        let id = entry.id().as_str();
        if only.is_some_and(|only| only != id) {
            continue;
        }
        match entry.applies() {
            Applies::Expression => {
                for result_length in ResultLength::ALL {
                    if coverage.methods.contains(&(id, result_length))
                        || attempted.contains(&(id, result_length))
                    {
                        continue;
                    }
                    attempted.insert((id, result_length));
                    let mut chosen = None;
                    for (context, class) in
                        planner.insertion_points(number, result_length, INSERTION_POINTS_TRIED)
                    {
                        let made = long_expression(
                            planner,
                            &coverage.methods,
                            number,
                            context,
                            class,
                            result_length,
                        );
                        let (document, at) = made_document(planner, &made);
                        let document = filled(&document);
                        let held = walked_calls(&document, &made);
                        // The method the expression is for stands where the walk says it does.
                        let allows = made.methods.iter().zip(&held).any(
                            |((method, _), (follows, allowed))| {
                                *method == id && *follows == Some(result_length) && *allowed
                            },
                        );
                        let first = chosen.is_none();
                        if allows || first {
                            chosen = Some((made, document, at, held, context, class));
                        }
                        if allows {
                            break;
                        }
                    }
                    let Some((made, document, at, held, context, class)) = chosen else {
                        continue;
                    };
                    let outer = planner.grid.contexts[context].outer();
                    let allowed_before: Vec<bool> =
                        held.iter().map(|(_, allowed)| *allowed).collect();
                    let document = fold_parameters(
                        document,
                        &at,
                        &made,
                        &allowed_before,
                        outer,
                        &mut coverage.parameters,
                    );
                    // What a parameter given to a method does to what follows it is the walk's to
                    // say, so what the expression holds is read from the finished document.
                    for ((method, _), (follows, allowed)) in
                        made.methods.iter().zip(walked_calls(&document, &made))
                    {
                        if let (true, Some(follows)) = (allowed, follows) {
                            coverage.methods.insert((method, follows));
                        }
                    }
                    cases.push(Case {
                        name: format!(
                            "{id} after {} {} in {}",
                            class.name(),
                            result_length.name(),
                            context_words(planner.grid.contexts[context])
                        ),
                        document,
                    });
                }
            }
            Applies::Function => {
                if let Some(context) = first_root_context(planner.grid, number)
                    && !["polars.col", "polars.lit"].contains(&id)
                {
                    functions.push(function_root_case(planner, id, context));
                }
            }
            Applies::Condition => {
                if id == "polars.when"
                    && let Some(context) = first_root_context(planner.grid, number)
                {
                    functions.push(function_root_case(planner, id, context));
                }
            }
            Applies::Frame | Applies::Grouped | Applies::Reader | Applies::Writer => {}
        }
    }
    (cases, functions)
}

/// The document with every parameter the engine offers given to each method of `made`, where
/// that leaves the walk allowing the methods it allowed before, and the parameters given noted.
fn fold_parameters(
    mut document: Document,
    at: &Location,
    made: &Made,
    allowed_before: &[bool],
    outer: Outer,
    given: &mut HashSet<(&'static str, &'static str)>,
) -> Document {
    let outcome = outcome_word(&document);
    for (index, (id, _)) in made.methods.iter().enumerate() {
        let method = at
            .clone()
            .then(dageist_engine_contract::Segment::Method(index));
        let candidate = with_all_parameters(&document, &method, outer);
        if allowed_methods(&candidate, made) == allowed_before
            && outcome_word(&candidate) == outcome
        {
            for parameter in given_parameters(&candidate, &method) {
                given.insert((id, parameter));
            }
            document = candidate;
        }
    }
    document
}

/// What running the first step of `document` came to, in a word: valid, refused for a reason of
/// the document, or incomplete.
pub(super) fn outcome_word(document: &Document) -> String {
    let reported = super::source::report(document);
    match reported
        .steps()
        .first()
        .map(dageist_editor::document::StepReport::outcome)
    {
        Some(dageist_editor::document::Outcome::Valid { .. }) => "valid".to_owned(),
        Some(dageist_editor::document::Outcome::Refused(refusal)) => {
            format!("refused {:?}", std::mem::discriminant(refusal.cause()))
        }
        Some(dageist_editor::document::Outcome::Incomplete { .. }) => "incomplete".to_owned(),
        Some(dageist_editor::document::Outcome::NotRun { .. }) | None => "not run".to_owned(),
    }
}

/// What the walk says of each method of `made` where `document` puts it: the shape of the value
/// it follows, and whether it allows the method there.
fn walked_calls(document: &Document, made: &Made) -> Vec<(Option<ResultLength>, bool)> {
    let reported = super::source::report(document);
    let Some(step) = reported.steps().first() else {
        return vec![(None, false); made.methods.len()];
    };
    // The expression made is the one whose walk has the most calls: its arguments are walked too.
    let walked = step
        .walk()
        .expressions()
        .iter()
        .max_by_key(|walked| walked.calls().len());
    (0..made.methods.len())
        .map(|at| {
            let walked_call = walked.and_then(|walked| walked.calls().get(at + 1));
            (
                walked_call
                    .and_then(dageist_editor::document::WalkedCall::follows)
                    .and_then(result_length_of),
                walked_call
                    .and_then(dageist_editor::document::WalkedCall::verdict)
                    .is_some_and(allowed::Verdict::is_allowed),
            )
        })
        .collect()
}

/// Whether the walk allows each method of `made` where `document` puts it.
fn allowed_methods(document: &Document, made: &Made) -> Vec<bool> {
    walked_calls(document, made)
        .into_iter()
        .map(|(_, allowed)| allowed)
        .collect()
}

/// The documents of the roots of an expression besides a function: a column, a connected value
/// or list, an integer, float, string or Boolean literal, and an expression still to be picked;
/// each alone, and with a method after it where the engine allows one.
pub(super) fn root_cases(planner: &mut Planner<'_>) -> Vec<Case> {
    let select = Context::step(Outer::Select);
    let context = planner.grid.context_at(select);
    let mut cases = Vec::new();
    let hosted = host_in(select, Representative::Int64);

    // The first method the engine allows after a value of a class and a shape.
    let first_method = |after: After| -> Option<&'static str> {
        let at = planner.grid.after_at(after);
        planner
            .grid
            .entries
            .iter()
            .enumerate()
            .find(|(number, entry)| {
                entry.applies() == Applies::Expression
                    && matches!(
                        planner.grid.cell(context, at, *number),
                        Cell::Allowed { .. }
                    )
            })
            .map(|(_, entry)| entry.id().as_str())
    };

    let roots: Vec<(&str, Root, After)> = vec![
        (
            "a column",
            column_root(super::source::column_of(Representative::Int64)).expect("a column"),
            After::Value {
                dtype: Representative::Int64,
                result_length: ResultLength::FrameLength,
            },
        ),
        (
            "a connected value",
            Root::Input(VALUE.to_owned()),
            After::Value {
                dtype: Representative::Int64,
                result_length: ResultLength::Scalar,
            },
        ),
        (
            "a connected list",
            Root::Input(LIST.to_owned()),
            After::Value {
                dtype: Representative::String,
                result_length: ResultLength::FrameLength,
            },
        ),
        (
            "an integer literal",
            literal_root(Value::Integer(12)),
            After::Value {
                dtype: Representative::Int32,
                result_length: ResultLength::Scalar,
            },
        ),
        (
            "a float literal",
            literal_root(Value::Float(1.5)),
            After::Value {
                dtype: Representative::Float64,
                result_length: ResultLength::Scalar,
            },
        ),
        (
            "a string literal",
            literal_root(Value::String("text".to_owned())),
            After::Value {
                dtype: Representative::String,
                result_length: ResultLength::Scalar,
            },
        ),
        (
            "a Boolean literal",
            literal_root(Value::Boolean(Some(true))),
            After::Value {
                dtype: Representative::Boolean,
                result_length: ResultLength::Scalar,
            },
        ),
    ];
    for (name, root, after) in roots {
        let alone = hosted
            .document
            .set_root(&hosted.at, root)
            .unwrap_or_else(|error| panic!("{name} is not the root of the expression: {error}"));
        cases.push(Case {
            name: format!("{name} alone"),
            document: filled(&alone),
        });
        if let Some(method) = first_method(after) {
            let followed = with_method(
                &alone,
                &hosted.at,
                0,
                method,
                &InsertionPoint::new(select, after),
                class_of(after),
            );
            cases.push(Case {
                name: format!("{name} followed by {method}"),
                document: filled(&followed),
            });
        }
    }
    // An expression still to be picked: the step is incomplete, and no method follows.
    cases.push(Case {
        name: "no root picked for the expression".to_owned(),
        document: hosted.document.clone(),
    });
    cases
}

/// The root `polars.lit` of an expression, holding the literal `value`.
fn literal_root(value: Value) -> Root {
    Root::Call(call("polars.lit", vec![("value", value)]))
}

/// The documents of conditions: a `when` with every call of a condition the catalogue has, in
/// the order they come to, and a condition that ends and is followed by a method.
pub(super) fn condition_cases(planner: &Planner<'_>) -> Vec<Case> {
    let select = Context::step(Outer::Select);
    let hosted = host_in(select, Representative::Int64);
    let boolean = column_of(Representative::Boolean);
    let integer = column_of(Representative::Int64);
    let tests = || Value::List(vec![column(&boolean)]);
    let when = |id: &str| call(id, vec![("predicates", tests())]);
    let value = |id: &str| call(id, vec![("statement", column(&integer))]);
    let long = checked_expression(
        Root::Call(when("polars.when")),
        vec![
            value("When.then"),
            when("Then.when"),
            value("ChainedWhen.then"),
            when("ChainedThen.when"),
            value("ChainedWhen.then"),
            value("ChainedThen.otherwise"),
        ],
    )
    .expect("a condition with every method");
    let short = checked_expression(
        Root::Call(when("polars.when")),
        vec![value("When.then"), value("Then.otherwise")],
    )
    .expect("a condition");
    let put = |expression: Expression| {
        hosted
            .document
            .set_argument(&hosted.at, Value::Expression(expression))
            .expect("the condition is put in the step")
    };
    // Every parameter the engine offers of the `when` and of the calls that begin a further case.
    let every_parameter = |document: Document| {
        let mut document = with_all_parameters(
            &document,
            &hosted.at.clone().then(Segment::Root),
            Outer::Select,
        );
        for (at, method) in long.methods().iter().enumerate() {
            if method.entry_id().ends_with(".when") {
                document = with_all_parameters(
                    &document,
                    &hosted.at.clone().then(Segment::Method(at)),
                    Outer::Select,
                );
            }
        }
        document
    };
    let after = After::Value {
        dtype: Representative::Int64,
        result_length: ResultLength::FrameLength,
    };
    let method = first_method(planner.grid, select, after);
    let mut ended = put(short.clone());
    if let Some(method) = method {
        ended = with_method(
            &ended,
            &hosted.at,
            short.methods().len(),
            method,
            &InsertionPoint::new(select, after),
            Representative::Int64,
        );
    }
    vec![
        Case {
            name: "a condition with every method of one".to_owned(),
            document: every_parameter(put(long.clone())),
        },
        Case {
            name: "a condition followed by a method".to_owned(),
            document: ended,
        },
    ]
}

/// The first method the engine allows in `context` after `after`.
fn first_method(grid: &Grid, context: Context, after: After) -> Option<&'static str> {
    let at = grid.after_at(after);
    let context = grid.context_at(context);
    grid.entries
        .iter()
        .enumerate()
        .find(|(number, entry)| {
            entry.applies() == Applies::Expression
                && !needs_arguments(entry)
                && matches!(grid.cell(context, at, *number), Cell::Allowed { .. })
        })
        .map(|(_, entry)| entry.id().as_str())
}

/// One document for each context: an expression there with a root and no method, so that every
/// position that holds an expression, and every way inside one, has a document of its own.
pub(super) fn context_cases(planner: &Planner<'_>) -> Vec<Case> {
    planner
        .grid
        .contexts
        .iter()
        .map(|context| {
            let hosted = host_in(*context, Representative::Int64);
            let root = root_of(context.outer(), Representative::Int64);
            let document = with_root(&hosted.document, &hosted.at, &root);
            Case {
                name: format!("a root alone in {}", context.name()),
                document: filled(&document),
            }
        })
        .collect()
}

/// How many classes and shapes a method is tried after in a context before the walk is taken to
/// disagree with the tables there.
const TRIED_IN_A_CONTEXT: usize = 12;

/// One expression that holds a method in each context but a select's own, which holds all of
/// them: the first method that needs no argument that the engine allows there after a value of a
/// class and shape that an expression can be brought to, and that the walk of the document allows
/// too. A context in which the engine allows no method has none.
pub(super) fn context_method_cases(planner: &mut Planner<'_>) -> Vec<Case> {
    let grid = planner.grid;
    let select = grid.context_at(Context::step(Outer::Select));
    let mut cases = Vec::new();
    for context in (0..grid.contexts.len()).filter(|context| *context != select) {
        let found = grid.contexts[context];
        let mut candidates: Vec<(usize, Representative, ResultLength)> = Vec::new();
        for result_length in [
            ResultLength::FrameLength,
            ResultLength::Scalar,
            ResultLength::Counted,
        ] {
            for class in Representative::ALL {
                let after = grid.after_at(After::Value {
                    dtype: class,
                    result_length,
                });
                for (number, entry) in grid.entries.iter().enumerate() {
                    if entry.applies() == Applies::Expression
                        && !needs_arguments(entry)
                        && matches!(grid.cell(context, after, number), Cell::Allowed { .. })
                        && planner.reach(context).contains_key(&(class, result_length))
                        && candidates.len() < TRIED_IN_A_CONTEXT
                    {
                        candidates.push((number, class, result_length));
                    }
                }
            }
        }
        for (number, class, result_length) in candidates {
            let id = grid.entries[number].id().as_str();
            let mut route = planner.reach(context)[&(class, result_length)].clone();
            route.methods.push((
                id,
                After::Value {
                    dtype: class,
                    result_length,
                },
            ));
            let made = Made {
                context,
                root: route.root,
                methods: route.methods,
            };
            let (document, _) = made_document(planner, &made);
            let document = filled(&document);
            let held = walked_calls(&document, &made);
            if held.last().is_some_and(|(_, allowed)| *allowed) {
                cases.push(Case {
                    name: format!(
                        "{id} after {} {} in {}",
                        class.name(),
                        result_length.name(),
                        found.name()
                    ),
                    document,
                });
                break;
            }
        }
    }
    cases
}

/// The documents that give an entry the parameters no expression has given it: the method after a
/// value it is allowed after, or the root function of an expression, with every parameter the
/// engine offers.
pub(super) fn parameter_cases(planner: &mut Planner<'_>, coverage: &mut Coverage) -> Vec<Case> {
    let mut cases = Vec::new();
    let entries = planner.grid.entries.clone();
    for (number, entry) in entries.iter().enumerate() {
        let id = entry.id().as_str();
        let missing: Vec<&'static str> = entry
            .parameters()
            .iter()
            .filter(|held| held.offered() && !coverage.parameters.contains(&(id, held.name())))
            .map(dageist_catalog::Parameter::name)
            .collect();
        if missing.is_empty() || entry.applies() == Applies::Condition && id != "polars.when" {
            continue;
        }
        let document = match entry.applies() {
            Applies::Expression => {
                let Some((context, class, result_length)) =
                    ResultLength::ALL.into_iter().find_map(|result_length| {
                        planner
                            .insertion_points(number, result_length, 1)
                            .first()
                            .map(|(context, class)| (*context, *class, result_length))
                    })
                else {
                    continue;
                };
                let made = long_expression(
                    planner,
                    &Coverage::default().methods,
                    number,
                    context,
                    class,
                    result_length,
                );
                // Only the method itself: what follows it in a long expression is not what is
                // asked.
                let made = Made {
                    methods: made
                        .methods
                        .into_iter()
                        .take_while(|(method, _)| *method != id)
                        .chain([(
                            id,
                            After::Value {
                                dtype: class,
                                result_length,
                            },
                        )])
                        .collect(),
                    ..made
                };
                let (document, at) = made_document(planner, &made);
                let call = at.then(Segment::Method(made.methods.len() - 1));
                let outer = planner.grid.contexts[context].outer();
                with_all_parameters(&filled(&document), &call, outer)
            }
            Applies::Function | Applies::Condition => {
                let hosted = host_in(Context::step(Outer::Select), Representative::Int64);
                let root = match id {
                    "polars.col" => {
                        column_root(column_of(Representative::Int64)).expect("a column")
                    }
                    "polars.lit" => literal_root(Value::Integer(12)),
                    _ => {
                        let Some(context) = first_root_context(planner.grid, number) else {
                            continue;
                        };
                        let hosted = host_in(planner.grid.contexts[context], Representative::Int64);
                        let document =
                            with_root(&hosted.document, &hosted.at, &CorpusRoot::Function(id));
                        let call = hosted.at.then(Segment::Root);
                        let outer = planner.grid.contexts[context].outer();
                        let document = with_all_parameters(&filled(&document), &call, outer);
                        for parameter in given_parameters(&document, &call) {
                            coverage.parameters.insert((id, parameter));
                        }
                        cases.push(Case {
                            name: format!("{id} given every parameter"),
                            document,
                        });
                        continue;
                    }
                };
                let document = hosted
                    .document
                    .set_root(&hosted.at, root)
                    .expect("the root is put in the step");
                let call = hosted.at.then(Segment::Root);
                with_all_parameters(&filled(&document), &call, Outer::Select)
            }
            Applies::Frame | Applies::Grouped | Applies::Reader | Applies::Writer => continue,
        };
        for parameter in missing {
            coverage.parameters.insert((id, parameter));
        }
        cases.push(Case {
            name: format!("{id} given every parameter"),
            document,
        });
    }
    cases
}
