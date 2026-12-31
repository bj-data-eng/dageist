//! The case target: generating, the codec, the comparison of what the tables
//! predict with what Polars does, and the smaller cases reduction tries.

use std::cell::RefCell;
use std::collections::BTreeMap;

use dageist_engine_contract::{Call, Expression, Location, Root};
use dageist_fuzz::registry::FuzzManifest;
use dageist_fuzz::{
    CaseOutcome, CaseTarget, FailureClass, FailureKey, FuzzError, FuzzErrorKind, Generation,
    GenerationRejection, PropertyId, Result, TargetDescriptor,
};
use dageist_polars_fuzz::ask::Connected;
use polars::prelude::{DataFrame, DataType, Series};

use super::case::Case;
use super::counts;
use super::generate::{Focus, generate};
use super::limits::{
    Limit, a_key_drops_values, as_a_select, excuses, excuses_a_refused_prefix,
    is_the_same_objection, keys_as_a_select, strict,
};
use super::observe::{
    NAMINGS, Observed, Refusal, Rows, Seen, Stage, Tables, is_the_targets_own, observe,
    observe_checked, refused_in_memory_on,
};
use super::predict::{Prediction, Refused, Source, Verdict, predict};
use super::probe::{
    Settled, Subexpression, cases_of_the_subexpression, expression_through_the_refused_call,
    is_a_predicate_rule, same_reason, settle, settle_apart,
};
use super::reduce::candidates;

/// The named rules that are stricter than Polars by design, each with why. A
/// rule that refuses what Polars allows and is not here is a disagreement.
const STRICTER_BY_DESIGN: [(&str, &str); 12] = [
    (
        "cat-to-takes-codes",
        "`cat.to` of a `String` is refused, though Polars takes it as codes, so that a string that is no number becomes a null with no error",
    ),
    (
        "array-width-is-a-literal",
        "the width of an `Array` of `linear_spaces` is an integer literal, though Polars takes such a literal cast to an integer dtype, too",
    ),
    (
        "pivot-aggregate-gives-one-value",
        "a pivot's aggregate gives one value per group, though Polars lets a running value stand",
    ),
    (
        "arrays-meet-at-one-width",
        "the arrays in an operation are of one width that is known, though Polars may not evaluate the branch that holds them",
    ),
    (
        "element-dtype-is-measured",
        "a method that depends on the element is not run on one the tables do not measure, which Polars may panic on",
    ),
    (
        "is-in-takes-a-list",
        "is_in is not given a collection nested as deeply as the value it follows, though Polars 2.2.0 accepts it with a warning that it is ambiguous and deprecated (pola-rs/polars#22149)",
    ),
    (
        "to-struct-names-are-distinct",
        "no two names are given to the fields of a struct a list or an array is made, though Polars 2.2.0 accepts them and builds a struct that disagrees with itself (pola-rs/polars#30725)",
    ),
    (
        "struct-is-filled-forward-or-backward",
        "a struct is filled only forward or backward, though Polars fills it by any strategy where it holds no null",
    ),
    (
        "kept-order-needs-keys-of-the-rows",
        "a key that takes some of the values gives as many as the arguments or the data decide, which Polars refuses where the order is kept unless by chance of the sample's rows they are the rows' or one value, as a filter that keeps one row, a drop that finds no null and the first rows that are all of them are",
    ),
    (
        "nanosecond-moment-is-held",
        "a datetime made in nanoseconds of a subexpression that the rows decide is not made, though Polars makes it where the rows hold only datetimes that nanoseconds hold",
    ),
    (
        "nanosecond-moment-has-a-year",
        "the format string that parses a string into a `Datetime` in nanoseconds holds a year, though Polars accepts one without a year where each string of the rows fails to match it",
    ),
    (
        "element-dtype-is-implemented",
        "a method that Polars panics on for an element is not run on it, though Polars may not evaluate it",
    ),
];

/// What the outcome of a case says where a named rule refuses what Polars' streaming engine
/// runs and its in-memory engine refuses, for what the rule names.
pub const STRICTER_THAN_THE_STREAMING_ENGINE: &str = "stricter than Polars' streaming engine";

/// What the outcome of a case says where the tables refuse a subexpression that Polars
/// does not evaluate, and a probe of the subexpression shows the tables right.
pub const STRICTER_WHERE_UNEVALUATED: &str =
    "stricter where Polars does not evaluate the subexpression";

/// What the outcome of a case says where the tables and Polars both refuse it, and
/// not for the same reason: Polars never judged what the tables did, so the case is
/// no agreement about the refusal, and is counted apart from the agreeing ones.
pub const REFUSED_FOR_ANOTHER_REASON: &str = "refused by both, for another reason";

pub const TARGET: &str = "dageist-polars-fuzz::allowed-combinations";
pub const ALLOWANCE: &str = "dageist-polars-fuzz::tables-predict-allowance";
pub const DTYPES: &str = "dageist-polars-fuzz::tables-predict-dtypes";
pub const ASKER: &str = "dageist-polars-fuzz::asker-agrees-with-engine";

pub struct AllowedTarget {
    descriptor: TargetDescriptor,
    /// The methods the cases it makes are focused on, if any.
    focus: Option<Focus>,
}

impl Default for AllowedTarget {
    fn default() -> Self {
        Self::new()
    }
}

impl AllowedTarget {
    pub fn new() -> Self {
        Self::described_by(include_str!("descriptor.toml"))
    }

    /// The target of the descriptor `text` writes, which is `descriptor.toml` for the target a
    /// campaign runs and another where a test needs a ceiling or a bound of its own.
    pub fn described_by(text: &str) -> Self {
        let manifest: FuzzManifest =
            toml::from_str(text).expect("the descriptor of the target is valid");
        let descriptor = manifest
            .targets
            .into_iter()
            .find(|target| target.id().as_str() == TARGET)
            .expect("the descriptor declares the target");
        Self {
            descriptor,
            focus: None,
        }
    }

    /// The target that makes cases focused on `focus`, if it is one.
    pub fn with_focus(self, focus: Option<Focus>) -> Self {
        Self { focus, ..self }
    }

    fn property(name: &str) -> PropertyId {
        PropertyId::new(name).expect("a declared property")
    }
}

thread_local! {
    /// How many cases ended each way, and why not when they did not check one,
    /// on the thread that evaluates them, so that tests that run at once do not
    /// count each other's.
    static TALLY: RefCell<BTreeMap<String, u64>> = const { RefCell::new(BTreeMap::new()) };
}

fn tally(what: impl Into<String>) {
    TALLY.with(|tally| *tally.borrow_mut().entry(what.into()).or_default() += 1);
}

/// How many cases ended each way, and why not when they did not check one.
pub type Tally = BTreeMap<String, u64>;

/// What was tallied on this thread since the last call, which a campaign adds to what
/// the cases it ran in other processes tallied.
pub fn take_counts() -> Tally {
    TALLY.with(|tally| std::mem::take(&mut *tally.borrow_mut()))
}

/// What was tallied on this thread since the last call, one line each, and the
/// totals of cases that agreed, that both refused for another reason than each
/// other's, that a limit excused, that a named rule was stricter in, and that were
/// disagreements.
pub fn take_tally() -> Vec<String> {
    tally_lines(&take_counts())
}

/// `tallied` as lines: one for each way a case ended, then the totals.
pub fn tally_lines(tallied: &Tally) -> Vec<String> {
    let total = |prefix: &str| -> u64 {
        tallied
            .iter()
            .filter(|(what, _)| what.starts_with(prefix))
            .map(|(_, count)| count)
            .sum()
    };
    let totals = [
        ("agreeing", total("agree:")),
        ("refused by both, for another reason", total("both refuse")),
        ("excused by a limit", total("not covered")),
        (
            "refused where Polars does not evaluate the subexpression",
            total("stricter where"),
        ),
        (
            "refused by a rule that is stricter than Polars",
            total("rule stricter"),
        ),
        (
            "refused where a count is the rows by chance",
            total("stricter by design"),
        ),
        ("disagreeing", total("disagreement:")),
    ];
    let mut lines: Vec<String> = tallied
        .iter()
        .map(|(what, count)| format!("{count:>6}  {what}"))
        .collect();
    lines.push("total:".to_owned());
    lines.extend(
        totals
            .iter()
            .map(|(what, count)| format!("{count:>6}  cases {what}")),
    );
    lines
}

/// What the tables predicted of the case, what Polars did, and which limits
/// excuse the difference, in words.
pub fn describe(case: &Case) -> String {
    let prediction = predict(case);
    let observed = observe(case);
    let predicted = match &prediction.verdict {
        Verdict::Allows => "the tables allow it".to_owned(),
        Verdict::Refuses(refused) => format!(
            "the tables refuse it at {} ({}): {}",
            refused.at,
            match (&refused.source, refused.stage) {
                (Source::Polars, Some(stage)) => format!("Polars, {stage:?}"),
                (Source::Polars, None) => "Polars".to_owned(),
                (Source::Rule(rule), _) => format!("the rule {rule}"),
                (Source::Silent, _) => "the tables are silent".to_owned(),
            },
            refused.reason
        ),
        Verdict::Undetermined(why) => format!("the tables cannot say: {why}"),
    };
    let done = observed.refusal.as_ref().map_or_else(
        || "Polars allows it".to_owned(),
        |refusal| {
            format!(
                "Polars refuses it at {} ({}): {}",
                refusal.at,
                refusal.stage.name(),
                refusal.reason
            )
        },
    );
    let excused = excuses(case, &prediction, &observed);
    // The order the case is judged in: the subexpression as written, then the limits, then
    // the refused call apart from what surrounds it.
    let probed = match (&prediction.verdict, &observed.refusal) {
        (Verdict::Refuses(refused), None) => probe_of(case, refused).or_else(|| {
            excused
                .is_empty()
                .then(|| probe_apart(case, refused, &prediction, &observed))
                .flatten()
        }),
        _ => None,
    }
    .map_or_else(String::new, |settled| {
        format!("\nprobe: {}", settled.said())
    });
    let limits: Vec<&str> = excused.iter().map(|limit| limit.slug()).collect();
    format!(
        "{predicted}\n{done}{probed}\nexcused by: {}",
        if limits.is_empty() {
            "no limit".to_owned()
        } else {
            limits.join(", ")
        }
    )
}

/// What a probe of the subexpression the tables refuse, as it is written, shows, unless
/// the limits are held to everything.
fn probe_of(case: &Case, refused: &Refused) -> Option<Settled> {
    if strict() {
        return None;
    }
    settle(case, refused)
}

/// What a probe of the refused call apart from what surrounds it shows, unless
/// the limits are held to everything.
fn probe_apart(
    case: &Case,
    refused: &Refused,
    prediction: &Prediction,
    observed: &Observed,
) -> Option<Settled> {
    if strict() {
        return None;
    }
    settle_apart(case, refused, prediction, observed)
}

/// The outcome of a case where the tables refuse a subexpression Polars does not
/// evaluate, and the probe `settled` of the subexpression shows the tables right.
fn stricter(settled: Option<Settled>, what: &str) -> Option<Result<CaseOutcome>> {
    let settled = settled?;
    tally(format!("{STRICTER_WHERE_UNEVALUATED}: {what}"));
    Some(CaseOutcome::expected_rejection(
        Vec::new(),
        one_line(&format!("{STRICTER_WHERE_UNEVALUATED}: {}", settled.said())),
    ))
}

/// The outcome of a case where the tables refuse a count that Polars allows because the count is
/// the table's rows, or one value, by chance, which the case on more rows shows.
fn by_design(case: &Case, refused: &Refused, what: &str) -> Option<Result<CaseOutcome>> {
    if strict() {
        return None;
    }
    let settled = counts::settle(case, refused)?;
    tally(format!("{}: {what}", counts::STRICTER_BY_DESIGN));
    Some(CaseOutcome::expected_rejection(
        Vec::new(),
        one_line(&settled.said()),
    ))
}

/// The rule that is stricter than Polars' streaming engine by design: a default of many values
/// beside a scalar. The streaming engine broadcasts the scalar there, and the in-memory engine
/// refuses for the lengths the rule names.
const REPLACEMENT_RULE: &str = "replacement-values-match-in-number";

/// What Polars' in-memory engine says of a replacement given values of other numbers than it takes:
/// the refusals for the lengths of what a replacement lists and of its default, and, where the
/// values it follows are as many as the data leave, the refusal of its default beside them.
const LENGTHS_OF_A_REPLACEMENT: [&str; 3] = [
    "input for `replace_strict` must have the same length as the input or have length 1",
    "input for `replace` must have the same length as `old` or have length 1",
    "for `replace_strict` have different lengths",
];

/// Whether a refusal is one of those for the lengths of a replacement, and no refusal for the
/// lengths of another function, as the generic words of a length mismatch are.
fn is_a_refusal_of_the_lengths_of_a_replacement(reason: &str) -> bool {
    LENGTHS_OF_A_REPLACEMENT
        .iter()
        .any(|words| reason.contains(words))
}

/// Whether the in-memory engine refuses `case` for the lengths of a replacement.
fn refused_in_memory_for_lengths(case: &Case, tables: Tables) -> Option<String> {
    refused_in_memory_on(case, tables)
        .filter(|reason| is_a_refusal_of_the_lengths_of_a_replacement(reason))
}

/// The outcome of a case where the rule that a replacement is given as many values as it takes
/// refuses what Polars' streaming engine runs, which the in-memory engine, asked as a control of
/// the subexpression the rule refused on its own, refuses for those lengths. The in-memory and the
/// streaming engine may both drop the subexpression where it stands, a sort key of a scalar as it
/// is, so the control asks of the subexpression alone, not of the step; a subexpression the
/// in-memory engine also runs settles nothing, nor does a subexpression whose first calls the
/// in-memory engine refuses for the same lengths.
fn by_in_memory_engine(case: &Case, refused: &Refused, rule: &str) -> Option<Result<CaseOutcome>> {
    if strict() || rule != REPLACEMENT_RULE {
        return None;
    }
    let reason = match cases_of_the_subexpression(case, refused) {
        Some(Subexpression {
            subexpression,
            before,
            tables,
        }) => {
            if before.is_some_and(|before| refused_in_memory_for_lengths(&before, tables).is_some())
            {
                return None;
            }
            refused_in_memory_for_lengths(&subexpression, tables)
        }
        None => refused_in_memory_for_lengths(case, Tables::default()),
    }
    .or_else(|| refused_in_memory_where_the_data_leave_fewer(case, refused))?;
    tally(format!("{STRICTER_THAN_THE_STREAMING_ENGINE}: {rule}"));
    Some(CaseOutcome::expected_rejection(
        Vec::new(),
        one_line(&format!(
            "{STRICTER_THAN_THE_STREAMING_ENGINE}: the in-memory engine refuses the subexpression where the streaming engine runs it: {reason}"
        )),
    ))
}

/// Why the in-memory engine refuses the item of the step that holds the refused location for the
/// lengths of a replacement, on rows of which every column holds a null, where it allows the
/// subexpression alone. A replacement of a scalar by columns gives a row for each value of `old`
/// that equals it once `old` is cast to its dtype, which the check for duplicates in `old` does not
/// see, so what follows it is given as many values as the data leave: the sample's rows make them
/// the rows, where a null in each column makes them fewer. The streaming engine runs what the
/// in-memory engine refuses for the same lengths.
///
/// The refusal is the refused subexpression's only where the subexpression is a replacement, the
/// item holds no other replacement than those of the subexpression, and the refusal names the call
/// the subexpression ends in: another replacement of the item, in its root, its arguments or
/// what follows the subexpression, may be what the in-memory engine refuses, which says nothing of
/// the subexpression.
fn refused_in_memory_where_the_data_leave_fewer(case: &Case, refused: &Refused) -> Option<String> {
    let (subexpression, last) = expression_through_the_refused_call(case, refused)?;
    if !matches!(last.as_str(), "Expr.replace" | "Expr.replace_strict") {
        return None;
    }
    let item = counts::only_the_item(case, refused)?;
    if replacements_in_the_step(&item) != replacements_in(&subexpression) {
        return None;
    }
    let tables = Tables {
        rows: Rows::Nulled,
        ..Tables::default()
    };
    let reason = refused_in_memory_for_lengths(&item, tables)?;
    let name = last.trim_start_matches("Expr.");
    reason.contains(&format!("`{name}`")).then_some(reason)
}

/// How many replacements an expression holds, in its own calls and in the expressions its calls are
/// given, at any depth.
fn replacements_in(expression: &Expression) -> usize {
    let calls: Vec<&Call> = match expression.root() {
        Root::Call(root) => std::iter::once(root).chain(expression.methods()).collect(),
        Root::Input(_) | Root::Hole => expression.methods().iter().collect(),
    };
    calls
        .iter()
        .map(|call| {
            usize::from(matches!(
                call.entry_id(),
                "Expr.replace" | "Expr.replace_strict"
            )) + call
                .arguments()
                .iter()
                .flat_map(|given| counts::expressions_of(given.value()))
                .map(replacements_in)
                .sum::<usize>()
        })
        .sum()
}

/// How many replacements the step of a case holds in all the expressions it is given.
fn replacements_in_the_step(case: &Case) -> usize {
    case.document.steps()[0]
        .call()
        .arguments()
        .iter()
        .flat_map(|given| counts::expressions_of(given.value()))
        .map(replacements_in)
        .sum()
}

/// The first words of a reason, as a name: the same disagreement is not
/// another one because a dtype or a number in its reason is.
fn reason_slug(reason: &str) -> String {
    let words: Vec<String> = reason
        .split(|character: char| !character.is_ascii_alphabetic())
        .filter(|word| word.len() > 1)
        .take(4)
        .map(str::to_ascii_lowercase)
        .collect();
    words.join("-")
}

fn failure(property: &str, discriminator: &str, detail: String) -> Result<CaseOutcome> {
    tally(format!("disagreement: {discriminator}"));
    CaseOutcome::failure(
        FailureKey::new(
            AllowedTarget::property(property),
            FailureClass::PropertyViolation,
            Some(discriminator.to_owned()),
        )?,
        one_line(&detail),
    )
}

fn one_line(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    // The contract admits a trimmed line of no more than 4096 bytes: the line is truncated where
    // either is reached, and a space it ends on is no subexpression of it.
    let mut cut = String::new();
    for character in line.chars().take(3000) {
        if cut.len() + character.len_utf8() > 4096 {
            break;
        }
        cut.push(character);
    }
    cut.trim_end().to_owned()
}

/// Whether Polars refused at a call that comes after the one the tables could not be asked of, in
/// the same expression: `why` names the location of that call before its colon, and `refused` is
/// the location of Polars' refusal, which differ only by the index of the method. The dtype before
/// the call that the tables were not told is not known, so what follows it is not asked either, and
/// Polars may refuse one of those calls where the tables say nothing.
fn is_a_later_method_of_the_expression(why: &str, refused: &str) -> bool {
    let method_of = |location: &str| -> Option<(String, usize)> {
        let (base, number) = location.rsplit_once(", method ")?;
        Some((base.to_owned(), number.parse().ok()?))
    };
    let Some((location, _)) = why.split_once(": ") else {
        return false;
    };
    match (method_of(location), method_of(refused)) {
        (Some((base, blind)), Some((other, refused))) => base == other && refused >= blind,
        _ => false,
    }
}

/// Whether Polars refused at a call inside an expression of which the tables said they could not
/// tell whether it may end: `why` names the location of the expression before its colon, and
/// `refused` is the location of Polars' refusal, which is a call of it, its root or a method.
/// What the expression's calls give is not known, so what Polars refuses of one of them contradicts
/// nothing the tables say.
fn is_inside_an_expression_that_may_not_end_for_all_the_tables_know(
    why: &str,
    refused: &str,
) -> bool {
    let Some((location, said)) = why.split_once(": ") else {
        return false;
    };
    said.starts_with("whether the expression may end in its context is not known")
        && refused
            .strip_prefix(location)
            .is_some_and(|inside| inside.starts_with(", "))
}

/// How the difference of a dtype says that the tables allow a subexpression and Polars refuses it,
/// which the limits excuse where they are the cause, as they do the refusal of the whole case.
const A_PREFIX_POLARS_REFUSES: &str = "the tables allow it, Polars refuses it";

/// What the tables predict of the dtypes, compared with what Polars says: the
/// first difference, if there is one.
fn dtype_difference(case: &Case, prediction: &Prediction, observed: &Observed) -> Option<String> {
    // The runner resolves the dtype of a prefix of an expression in a plain `select`, where
    // `element` stands nowhere: what it says of a pivot's aggregate that holds `element` in a
    // nested expression is not Polars' verdict on the pivot. A refusal predicted anywhere explains
    // a prefix that Polars refuses: the case is refused, and the prefix is one location where it
    // is. So does a refusal that Polars gives at schema resolution at the very call the tables said
    // they could not be asked about, for the expressions that hold the call: such an expression has
    // the dtype its own calls give, and the tables did not say the call allows it. Another
    // expression is refused for itself.
    let refused_anyway = |expression: &Location| match &prediction.verdict {
        Verdict::Refuses(_) => true,
        Verdict::Undetermined(why) => observed.refusal.as_ref().is_some_and(|refusal| {
            refusal.stage == Stage::Schema
                && (why.starts_with(&format!("{}: ", refusal.at))
                    || is_a_later_method_of_the_expression(why, &refusal.at)
                    || is_inside_an_expression_that_may_not_end_for_all_the_tables_know(
                        why,
                        &refusal.at,
                    ))
                && refusal
                    .location
                    .as_ref()
                    .is_some_and(|at| at.path().starts_with(expression.path()))
        }),
        Verdict::Allows => false,
    };
    let pivot = case.document.steps()[0].call().entry_id() == "LazyFrame.pivot";
    for expected in &prediction.expressions {
        let Some(seen) = observed
            .expressions
            .iter()
            .find(|seen| seen.location == expected.location)
        else {
            continue;
        };
        let compare = |what: String,
                       predicted: Option<dageist_catalog::allowed::Representative>,
                       found: &Seen| {
            let predicted = predicted?;
            match found {
                Seen::Dtype(_, name, Some(class)) if *class != predicted => Some(format!(
                    "{} {what}: the tables give {}, Polars gives {name}",
                    expected.location,
                    predicted.name()
                )),
                Seen::Refused(reason) if !pivot && !refused_anyway(&expected.location) => {
                    Some(format!(
                        "{} {what}: {A_PREFIX_POLARS_REFUSES}: {reason}",
                        expected.location
                    ))
                }
                _ => None,
            }
        };
        if let Some(difference) = compare("at the root".to_owned(), expected.root, &seen.root) {
            return Some(difference);
        }
        for (at, (predicted, found)) in expected.methods.iter().zip(&seen.methods).enumerate() {
            if let Some(difference) = compare(format!("after method {}", at + 1), *predicted, found)
            {
                return Some(difference);
            }
        }
    }
    None
}

/// How Polars words its refusal of a join whose keys have dtypes that do not match.
const KEYS_DO_NOT_MATCH: &str = "datatypes of join keys don't match";

/// How a refusal of the tables is worded when it is of where an expression may end.
const CANNOT_END: &str = "it cannot end here: ";

/// What Polars said, which the step words after the parameter it is about and `marker`, up to its
/// first blank line.
fn said_after<'a>(reason: &'a str, marker: &str) -> &'a str {
    let said = reason.split_once(marker).map_or(reason, |(_, said)| said);
    said.split("\n\n").next().unwrap_or(said)
}

/// The rule that a duration literal be one Polars parses.
const DURATION_RULE: &str = "duration-is-valid";

/// The rule that a time zone be one Polars reads.
const TIME_ZONE_RULE: &str = "time-zone-is-valid";

/// What Polars says of what a named rule is about, where it refuses the same: any
/// of these words. The rule that a pivot's aggregate give one value per group is not Polars':
/// it lets a running value stand, so it has no words, and Polars refusing a case it
/// refuses is never for it.
fn polars_words(rule: &str) -> &'static [&'static str] {
    match rule {
        "key-is-elementwise" => &["elementwise"],
        // The engine says `pl.element()` is allowed only in a body, and Polars says it is not
        // allowed outside one in its own words.
        "element-only-in-a-body" => &[
            "is allowed only in a body",
            "is not allowed in this context",
        ],
        "join-key-names-are-not-repeated" => &["repeated key names"],
        // Polars makes a literal of a `Datetime` made of numeric literals and names it by an alias.
        "folded-function-is-no-join-key" => &["'alias' is not allowed in a join key"],
        // The engine words a pattern it refuses with Polars' own words after its own, and
        // Polars words every refusal of a regular expression, which a size limit is one of,
        // as a regex error.
        "pattern-is-valid" => &["regex error"],
        // Polars words the refusal of a JSON path it cannot compile as an error compiling the path.
        "json-path-is-valid" => &["compiling JSON path"],
        "replacement-values-match-in-number" => &["must have the same length as"],
        // Polars finds no dtype that two zones have in common, and says it of a comparison as it
        // does of a difference or a fill.
        "moments-share-a-zone" => &[
            "could not evaluate",
            "failed to determine supertype",
            "is incompatible with expected type",
        ],
        // Polars refuses a window the value that a subexpression widened with the length of its
        // output.
        "window-input-is-not-widened" => &["output length of `map`"],
        _ => &[],
    }
}

/// Whether Polars refused the case for the reason the tables gave: the objection
/// and the call it names, for the tables' own refusals, and what Polars says of
/// what the rule is about, for a rule. What the target says of a schema is neither
/// the tables' nor Polars' reason, and agrees only with the same words.
fn refused_for_the_same_reason(refused: &Refused, refusal: &Refusal) -> bool {
    let tables = refused
        .reason
        .strip_prefix(CANNOT_END)
        .unwrap_or(&refused.reason);
    if is_the_targets_own(tables) || is_the_targets_own(&refusal.reason) {
        return tables == refusal.reason;
    }
    match &refused.source {
        Source::Polars => same_reason(&refused.source, tables, &refusal.reason),
        // The engine words a duration it refuses with Polars' own reason after its own statement.
        // Polars names which of the two dtypes it truncated, which is the one it holds the
        // `Datetime` values as.
        Source::Rule(rule) if *rule == DURATION_RULE => {
            let said = said_after(&refusal.reason, " is not a valid duration string: ");
            let alike = |text: &str| text.replace("a Datetime", "a Date");
            alike(tables).ends_with(&alike(said))
        }
        // The engine words a time zone it refuses with Polars' own reason after its own statement.
        Source::Rule(rule) if *rule == TIME_ZONE_RULE => {
            tables.ends_with(said_after(&refusal.reason, " is not a valid time zone: "))
        }
        Source::Rule(rule) => match polars_words(rule) {
            [] => same_reason(&refused.source, tables, &refusal.reason),
            words => words.iter().any(|said| refusal.reason.contains(said)),
        },
        Source::Silent => false,
    }
}

/// Whether a count of `extend_constant` in the case, written or calculated, is more than the grids
/// and the campaigns ask Polars for, on the rows of any of the tables the case is run on: the
/// sample, its rows again, with a null in each and tied.
fn extension_is_past_what_is_asked(case: &Case) -> bool {
    let text = String::from_utf8_lossy(&case.encode()).into_owned();
    [Rows::Sample, Rows::Repeated, Rows::Nulled, Rows::Tied]
        .into_iter()
        .any(|rows| {
            let frames = Tables {
                rows,
                ..Tables::default()
            }
            .of(case, &[DataType::Int64]);
            let table = |name: &str| frames.table(name, false);
            dageist_polars_fuzz::extension::past_what_is_asked(
                &text,
                &frames.rows,
                Connected::tables(&table),
            )
            .is_some()
        })
}

/// Whether a group or a window evaluates a constant body of `list.agg`, `arr.agg`, `arr.eval` or
/// `cumulative_eval` in the case, which Polars is not asked of.
pub(super) fn constant_body_is_in_a_group(case: &Case) -> bool {
    dageist_polars_fuzz::constant_body::is_in_a_group(&case.document.write())
}

/// Whether a `rolling` or a `group_by_dynamic` in the case can make more windows than the grids and
/// the campaigns ask of Polars, on the rows of any of the tables the case is run on. Polars
/// reserves memory for its windows before it refuses anything, and can fail to end.
pub(super) fn window_is_past_what_is_asked(case: &Case) -> bool {
    past_on_every_table(case, dageist_polars_fuzz::window_size::past_what_is_asked)
}

/// Whether a sample with replacement in the case asks Polars for more values than the grids and the
/// campaigns count, on the rows of any of the tables the case is run on: the sample, its rows
/// again, with a null in each and tied. Polars draws such a sample at once and refuses no size
/// first.
pub(super) fn sample_is_past_what_is_asked(case: &Case) -> bool {
    let text = case.document.write();
    [Rows::Sample, Rows::Repeated, Rows::Nulled, Rows::Tied]
        .into_iter()
        .any(|rows| {
            let frames = Tables {
                rows,
                ..Tables::default()
            }
            .of(case, &[DataType::Int64]);
            dageist_polars_fuzz::sample::past_what_is_asked(&text, &frames.held(), &[])
        })
}

/// Whether a range for each row in the case can make more values than the grids and the campaigns
/// ask of Polars, on the rows of any of the tables the case is run on: the sample, its rows again,
/// with a null in each and tied. Polars makes every list it is told to and refuses no size first.
pub(super) fn range_is_past_what_is_asked(case: &Case) -> bool {
    past_on_every_table(case, dageist_polars_fuzz::range_size::past_what_is_asked)
}

/// Whether a `repeat_by` in the case can make more values than the grids and the campaigns ask of
/// Polars, on the rows of any of the tables the case is run on. Polars makes every list it is told
/// to and refuses no size first.
pub(super) fn repeat_is_past_what_is_asked(case: &Case) -> bool {
    past_on_every_table(case, dageist_polars_fuzz::repeat_size::past_what_is_asked)
}

/// Whether a `reshape` or a `hist` in the case can make more values than the grids and the
/// campaigns ask of Polars, on the rows of any of the tables the case is run on. Polars makes them
/// before it refuses anything.
pub(super) fn shape_is_past_what_is_asked(case: &Case) -> bool {
    past_on_every_table(case, dageist_polars_fuzz::shape_size::past_what_is_asked)
}

/// Whether `past` says so of the case on any of the tables it is run on: the sample, its rows
/// again, with a null in each and tied.
fn past_on_every_table(case: &Case, past: fn(&str, &[&DataFrame], &[&Series]) -> bool) -> bool {
    let text = case.document.write();
    [Rows::Sample, Rows::Repeated, Rows::Nulled, Rows::Tied]
        .into_iter()
        .any(|rows| {
            let frames = Tables {
                rows,
                ..Tables::default()
            }
            .of(case, &[DataType::Int64]);
            past(&text, &frames.held(), &[])
        })
}

impl CaseTarget for AllowedTarget {
    type Case = Case;

    fn descriptor(&self) -> &TargetDescriptor {
        &self.descriptor
    }

    fn decode(&self, input: &[u8]) -> Result<Case> {
        if input.len() as u64 > self.descriptor.limits().bytes() {
            return Err(FuzzError::new(
                FuzzErrorKind::InvalidCase,
                "allowed combinations case",
                "the case is larger than the target admits",
            ));
        }
        Case::decode(input)
    }

    fn encode(&self, case: &Case) -> Result<Vec<u8>> {
        Ok(case.encode())
    }

    fn generate(&self, input: &[u8]) -> Result<Generation<Case>> {
        let Some(case) = generate(input, self.focus.as_ref()) else {
            return Ok(Generation::Rejected(GenerationRejection::new(
                "too little entropy to make a case from",
            )?));
        };
        // A focused campaign checks the methods in focus in every case, so a case drawn without
        // one is drawn again.
        if self
            .focus
            .as_ref()
            .is_some_and(|focus| !focus.is_held_by(&case.document))
        {
            tally("drawn again: no method in focus");
            return Ok(Generation::Rejected(GenerationRejection::new(
                "the case holds no method in focus",
            )?));
        }
        // A constant body of one of these methods that a group or a window evaluates reads memory
        // that nothing wrote, panics or ends the process, so such a case is drawn again.
        if constant_body_is_in_a_group(&case) {
            tally("drawn again: a constant body in a group or a window");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::CONSTANT_BODY_NOT_ASKED,
            )?));
        }
        // Polars makes the windows of a grouping and reserves memory for them before it refuses
        // anything, so a case of more is drawn again. The guards after it count an expression once
        // for each window.
        if window_is_past_what_is_asked(&case) {
            tally("drawn again: a window grouping that is no cell to run");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::WINDOW_NOT_ASKED,
            )?));
        }
        // Polars builds the column of the count `extend_constant` adds at once, so a case that asks
        // it for more values than a grid does, of a count it reads, is drawn again, as the cases
        // of the grids that name it unbuildable are.
        if extension_is_past_what_is_asked(&case) {
            tally("drawn again: a count of extend_constant that is no cell to run");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::EXTENSION_NOT_ASKED,
            )?));
        }
        // Polars draws a sample with replacement at once and refuses no size first, so a case that
        // asks one for more values than the grids count is drawn again, as a count of
        // `extend_constant` is.
        if sample_is_past_what_is_asked(&case) {
            tally("drawn again: a sample that is no cell to run");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::SAMPLE_NOT_ASKED,
            )?));
        }
        // A range for each row is made as long as its rows say and refuses no size first either.
        if range_is_past_what_is_asked(&case) {
            tally("drawn again: a range for each row that is no cell to run");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::RANGE_NOT_ASKED,
            )?));
        }
        // Nor does `repeat_by`.
        if repeat_is_past_what_is_asked(&case) {
            tally("drawn again: a repeat_by that is no cell to run");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::REPEAT_NOT_ASKED,
            )?));
        }
        // And a `reshape` or a `hist` makes its values before Polars refuses anything.
        if shape_is_past_what_is_asked(&case) {
            tally("drawn again: a reshape or a hist that is no cell to run");
            return Ok(Generation::Rejected(GenerationRejection::new(
                dageist_polars_fuzz::doc::SHAPE_NOT_ASKED,
            )?));
        }
        // The engine ends the whole run for an input over the ceiling the descriptor declares,
        // so a case that long is drawn again, as one that holds no method in focus is.
        if case.encode().len() as u64 > self.descriptor.limits().bytes() {
            tally("drawn again: longer than the target admits");
            return Ok(Generation::Rejected(GenerationRejection::new(
                "the case is longer than the target admits",
            )?));
        }
        Ok(Generation::Generated(case))
    }

    fn evaluate(&self, case: &Case) -> Result<CaseOutcome> {
        // A kept case, a replay and a candidate of the reducer never pass `generate`, so the size
        // of its windows and of a sample is read here before anything is asked.
        if constant_body_is_in_a_group(case) {
            tally("a constant body in a group or a window");
            return CaseOutcome::unsupported(dageist_polars_fuzz::doc::CONSTANT_BODY_NOT_ASKED);
        }
        if window_is_past_what_is_asked(case) {
            tally("a window grouping that is no cell to run");
            return CaseOutcome::unsupported(dageist_polars_fuzz::doc::WINDOW_NOT_ASKED);
        }
        if sample_is_past_what_is_asked(case) {
            tally("a sample that is no cell to run");
            return CaseOutcome::unsupported(dageist_polars_fuzz::doc::SAMPLE_NOT_ASKED);
        }
        if range_is_past_what_is_asked(case) {
            tally("a range for each row that is no cell to run");
            return CaseOutcome::unsupported(dageist_polars_fuzz::doc::RANGE_NOT_ASKED);
        }
        if repeat_is_past_what_is_asked(case) {
            tally("a repeat_by that is no cell to run");
            return CaseOutcome::unsupported(dageist_polars_fuzz::doc::REPEAT_NOT_ASKED);
        }
        if shape_is_past_what_is_asked(case) {
            tally("a reshape or a hist that is no cell to run");
            return CaseOutcome::unsupported(dageist_polars_fuzz::doc::SHAPE_NOT_ASKED);
        }
        let prediction = predict(case);
        let observed = observe_checked(case);
        // What the target asks of Polars for a step the walk refuses must be what the step
        // engine would give were it asked: where the walk allows the step both are asked.
        if let Some(drift) = &observed.drift {
            return failure(ASKER, "asker-differs-from-the-engine", drift.clone());
        }
        let allowed_by_polars = observed.refusal.is_none();
        if case.document.steps()[0].call().entry_id() == "LazyFrame.pivot" {
            tally("pivot case");
        }
        // One column of the other table holds one dtype, so where Polars gives keys that are paired
        // with it different ones and refuses the join for the dtypes of the keys, no dtype of the
        // column fits and the refusal is no matter of the tables. Polars joins integers of
        // different widths, so the keys differing is not enough.
        if observed.keys_conflict
            && observed
                .refusal
                .as_ref()
                .is_some_and(|refusal| refusal.reason.starts_with(KEYS_DO_NOT_MATCH))
        {
            tally("join keys of different dtypes share a column");
            return CaseOutcome::unsupported(
                "one column of the other table is paired with keys of different dtypes, or with a key of a dtype that no column has",
            );
        }
        let allowance = Self::property(ALLOWANCE);
        let dtypes = Self::property(DTYPES);
        let seen = || {
            observed.refusal.as_ref().map_or_else(
                || "Polars allows it".to_owned(),
                |refusal| {
                    format!(
                        "Polars refuses it at {} ({}): {}",
                        refusal.at,
                        refusal.stage.name(),
                        refusal.reason
                    )
                },
            )
        };
        let excused_by = |what: &str, limits: Vec<Limit>| -> Option<Result<CaseOutcome>> {
            if limits.is_empty() {
                return None;
            }
            let statements: Vec<&str> = limits.iter().map(|limit| limit.statement()).collect();
            let slugs: Vec<&str> = limits.iter().map(|limit| limit.slug()).collect();
            tally(format!("not covered ({what}): {}", slugs.join(" and ")));
            Some(CaseOutcome::expected_rejection(
                Vec::new(),
                statements.join("; "),
            ))
        };
        let excused = |what: &str| -> Option<Result<CaseOutcome>> {
            excused_by(what, excuses(case, &prediction, &observed))
        };
        // What the tables say of the dtypes is checked whatever the verdict.
        let dtype_checked = prediction.expressions.iter().any(|expected| {
            expected.root.is_some() || expected.methods.iter().any(Option::is_some)
        });
        // A step that groups that Polars refuses, and that the tables refuse or cannot say, is no
        // expression whose prefixes either gives the dtype of: the walk stops at the refusal and
        // what stands after it was not asked, and a default of the values of a group that Polars
        // refuses at execution is a list in its schema, which the walk does not widen.
        let both_refuse = !case.document.steps()[0].methods().is_empty()
            && !matches!(prediction.verdict, Verdict::Allows)
            && observed.refusal.is_some();
        if !both_refuse && let Some(difference) = dtype_difference(case, &prediction, &observed) {
            // A prefix that Polars refuses where the tables allow it is the refusal of the case a
            // limit may explain: it is not a dtype the tables got wrong.
            if difference.contains(A_PREFIX_POLARS_REFUSES)
                && let Some(outcome) = excused("allowed, Polars refuses")
            {
                return outcome;
            }
            // Where the tables cannot tell the case, the prefix is excused by what Polars refuses
            // of it alone, for the limit that names that.
            if matches!(prediction.verdict, Verdict::Undetermined(_))
                && let Some((_, reason)) =
                    difference.split_once(&format!("{A_PREFIX_POLARS_REFUSES}: "))
                && let Some(outcome) = excused_by(
                    "allowed, Polars refuses a prefix",
                    excuses_a_refused_prefix(case, &prediction, &observed, reason),
                )
            {
                return outcome;
            }
            let text = match &prediction.verdict {
                Verdict::Allows => "allows".to_owned(),
                Verdict::Refuses(refused) => format!("refuses ({})", refused.reason),
                Verdict::Undetermined(why) => format!("cannot say ({why})"),
            };
            return failure(
                DTYPES,
                "dtype-differs",
                format!("{difference}; as a whole the tables say {text}; {}", seen()),
            );
        }
        let mut checked = Vec::new();
        if dtype_checked {
            checked.push(dtypes);
        }
        match prediction.verdict.clone() {
            Verdict::Allows => {
                if !allowed_by_polars {
                    if let Some(outcome) = excused("allowed, Polars refuses") {
                        return outcome;
                    }
                    // A step that groups may hold two refusals of the rows, which Polars names in
                    // either order and with the values of either row it meets first, and a limit's
                    // control, which asks again, is then of the one named when it asks. The case is
                    // excused where a limit excuses a refusal that Polars names of it when it is
                    // observed again (the issue 234 tracks naming one).
                    if !case.document.steps()[0].methods().is_empty()
                        && observed
                            .refusal
                            .as_ref()
                            .is_some_and(|refusal| refusal.stage == Stage::Rows)
                    {
                        for _ in 0..NAMINGS {
                            let again = observe_checked(case);
                            if again.refusal.is_some()
                                && let Some(outcome) = excused_by(
                                    "allowed, Polars refuses, named again",
                                    excuses(case, &prediction, &again),
                                )
                            {
                                return outcome;
                            }
                        }
                    }
                    let why = observed
                        .refusal
                        .as_ref()
                        .map_or_else(String::new, |refusal| reason_slug(&refusal.reason));
                    return failure(
                        ALLOWANCE,
                        &format!("allowed-but-refused-{why}"),
                        format!("the tables allow it; {}", seen()),
                    );
                }
                checked.push(allowance);
                tally("agree: allowed");
            }
            Verdict::Refuses(refused) => match (refused.source.clone(), allowed_by_polars) {
                (Source::Polars, true) => {
                    let why = reason_slug(&refused.reason);
                    // What Polars refuses of the subexpression as written shows the tables
                    // right where it skips the subexpression; the limits then say what it
                    // evaluates and accepts; what is left is asked of the refused
                    // call apart from what surrounds it.
                    if let Some(outcome) = stricter(probe_of(case, &refused), &why) {
                        return outcome;
                    }
                    if let Some(outcome) = excused("refused, Polars allows") {
                        return outcome;
                    }
                    if let Some(outcome) =
                        stricter(probe_apart(case, &refused, &prediction, &observed), &why)
                    {
                        return outcome;
                    }
                    // A count that is the table's rows, or one value, by chance.
                    if let Some(outcome) = by_design(case, &refused, &why) {
                        return outcome;
                    }
                    // What a step that groups is given is judged as a select judges it, and the
                    // probes read the call of a step and not the calls after `group_by`: the
                    // expression alone in a select, refused by the tables and allowed by Polars as
                    // it is here, is excused as it is there.
                    if let Some(selected) = as_a_select(case, Some(&refused.location))
                        && case.document.steps()[0].call().entry_id() == "LazyFrame.group_by"
                        && matches!(
                            &predict(&selected).verdict,
                            Verdict::Refuses(alone)
                                if matches!(alone.source, Source::Polars)
                                    && is_the_same_objection(
                                        alone.stage.as_ref(),
                                        &alone.reason,
                                        refused.stage.as_ref(),
                                        &refused.reason,
                                    )
                        )
                        && observe_checked(&selected).refusal.is_none()
                        && let Ok(outcome) = self.evaluate(&selected)
                        && outcome.kind() == dageist_fuzz::OutcomeKind::ExpectedRejection
                    {
                        tally(format!("refused in a group, excused in a select: {why}"));
                        return Ok(outcome);
                    }
                    return failure(
                        ALLOWANCE,
                        &format!("refused-but-allowed-{why}"),
                        format!(
                            "the tables refuse it at {}: {}; Polars allows it",
                            refused.at, refused.reason
                        ),
                    );
                }
                (Source::Rule(rule), true) => {
                    // A named rule is dageist's, and may be stricter than
                    // Polars only where it is so by design, which is named.
                    // Any other rule refusing what Polars allows is a
                    // disagreement.
                    let Some((_, why)) = STRICTER_BY_DESIGN.iter().find(|(name, _)| *name == rule)
                    else {
                        // Polars does not evaluate everything: a probe of the subexpression
                        // says whether the rule is right where it does.
                        if let Some(outcome) = stricter(probe_of(case, &refused), rule) {
                            return outcome;
                        }
                        // What Polars does with the subexpression that the tables did not measure,
                        // which a limit names, as a rule is the tables'
                        // own.
                        if let Some(outcome) = excused("refused by a rule, Polars allows") {
                            return outcome;
                        }
                        // A rule that is no group's, as the predicate of a condition is, refuses
                        // the expression alone in a select as it does here, where it is excused.
                        if let Some(selected) = as_a_select(case, Some(&refused.location))
                            && case.document.steps()[0].call().entry_id() == "LazyFrame.group_by"
                            && matches!(
                                &predict(&selected).verdict,
                                Verdict::Refuses(alone)
                                    if matches!(&alone.source, Source::Rule(same) if *same == rule)
                            )
                            && observe_checked(&selected).refusal.is_none()
                            && let Ok(outcome) = self.evaluate(&selected)
                            && outcome.kind() == dageist_fuzz::OutcomeKind::ExpectedRejection
                        {
                            tally(format!(
                                "refused by a rule in a group, excused in a select: {rule}"
                            ));
                            return Ok(outcome);
                        }
                        // A count that is a key of a group by, beside the
                        // other keys: they are all asked as the items of a
                        // `select`, with the control that makes the count
                        // another.
                        if !case.document.steps()[0].methods().is_empty()
                            && let Some(selected) = keys_as_a_select(case)
                            && let Verdict::Refuses(alone) = predict(&selected).verdict
                            && matches!(&alone.source, Source::Rule(same) if *same == rule)
                            && observe_checked(&selected).refusal.is_none()
                            && let Some(outcome) = by_design(&selected, &alone, rule)
                        {
                            return outcome;
                        }
                        // A key that drops the nulls or the NaNs it reads gives as many values as
                        // the data leave, which the sample's rows, that
                        // hold none to drop, make the rows' by chance: the
                        // count is the data's, as a filter's is.
                        if !case.document.steps()[0].methods().is_empty()
                            && ["values-meet-in-count", "window-input-is-not-counted"]
                                .contains(&rule)
                            && a_key_drops_values(case)
                            && !strict()
                        {
                            tally(format!(
                                "{}: {rule} of a key that drops",
                                counts::STRICTER_BY_DESIGN
                            ));
                            return CaseOutcome::expected_rejection(
                                Vec::new(),
                                one_line(&format!(
                                    "{}: a key that drops the nulls or the NaNs it reads gives as many values as the data leave, which a sample with none to drop makes the rows' by chance: {}",
                                    counts::STRICTER_BY_DESIGN,
                                    refused.reason
                                )),
                            );
                        }
                        // A predicate the rule refuses may hold a call Polars refuses first,
                        // or may not be evaluated, so it is asked on a column of its dtype.
                        if is_a_predicate_rule(rule)
                            && let Some(outcome) =
                                stricter(probe_apart(case, &refused, &prediction, &observed), rule)
                        {
                            return outcome;
                        }
                        // A count that is the table's rows, or one value, by chance.
                        if let Some(outcome) = by_design(case, &refused, rule) {
                            return outcome;
                        }
                        // What Polars' streaming engine runs and its in-memory engine refuses.
                        if let Some(outcome) = by_in_memory_engine(case, &refused, rule) {
                            return outcome;
                        }
                        return failure(
                            ALLOWANCE,
                            &format!("rule-refuses-what-polars-allows-{rule}"),
                            format!(
                                "the rule {rule} refuses it at {}: {}; Polars allows it",
                                refused.at, refused.reason
                            ),
                        );
                    };
                    tally(format!("rule stricter than Polars: {rule}"));
                    return CaseOutcome::expected_rejection(
                        checked,
                        one_line(&format!(
                            "the rule {rule} refuses what Polars allows, as {why}: {}",
                            refused.reason
                        )),
                    );
                }
                (Source::Silent, _) => {
                    tally(format!("tables silent: {}", one_line(&refused.reason)));
                    return CaseOutcome::unsupported(one_line(&format!(
                        "the tables hold nothing for this: {}",
                        refused.reason
                    )));
                }
                (source, false) => {
                    checked.push(allowance);
                    // Both refuse; whether for the same reason decides what the case
                    // is evidence of: Polars judged what the tables did, or did not.
                    if let Some(refusal) = &observed.refusal
                        && !refused_for_the_same_reason(&refused, refusal)
                    {
                        tally(format!(
                            "both refuse, for another reason: the tables {} and Polars {}",
                            match &source {
                                Source::Rule(rule) => format!("by the rule {rule}"),
                                _ => reason_slug(&refused.reason),
                            },
                            reason_slug(&refusal.reason)
                        ));
                        return CaseOutcome::expected_rejection(
                            checked,
                            one_line(&format!(
                                "{REFUSED_FOR_ANOTHER_REASON}: the tables say {}; Polars says {}",
                                refused.reason, refusal.reason
                            )),
                        );
                    }
                    tally(match source {
                        Source::Rule(rule) => format!("agree: refused by the rule {rule}"),
                        _ => "agree: refused".to_owned(),
                    });
                }
            },
            Verdict::Undetermined(why) => {
                tally("undetermined");
                if checked.is_empty() {
                    return CaseOutcome::unsupported(one_line(&format!(
                        "the tables cannot be asked: {why}"
                    )));
                }
            }
        }
        CaseOutcome::evaluated(checked)
    }

    fn reduction_candidates(&self, case: &Case, emit: &mut dyn FnMut(Case) -> bool) -> Result<()> {
        for candidate in candidates(case) {
            if !emit(candidate) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use super::super::observe::refused_in_memory;
    use super::{is_a_refusal_of_the_lengths_of_a_replacement, one_line};

    #[test]
    fn a_truncated_detail_is_a_line_that_is_trimmed() {
        // The contract admits a detail that is trimmed, with no control character and no more than
        // 4096 bytes. A detail truncated at the 3000th character that is a space ends with it,
        // which ended a campaign on a probe whose reason ran past it.
        let cut_at_a_space = format!("{} {}", "a".repeat(2999), "b".repeat(10));
        let line = one_line(&cut_at_a_space);
        assert_eq!(line, "a".repeat(2999));
        // Characters of more than a byte do not make it longer than the contract admits.
        let line = one_line(&"é".repeat(4000));
        assert!(line.len() <= 4096, "{}", line.len());
        assert_eq!(line.trim(), line);
        assert_eq!(one_line("  one\ttwo \n three  "), "one two three");
    }

    #[test]
    fn a_case_that_both_engines_run_is_not_refused_by_the_control() {
        // `lit(null).over(lit(null))` and what follows it: Polars runs it in memory as it does on
        // the streaming engine, so the control says nothing and a refusal by a rule stays a
        // disagreement.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "tests/allowed_fuzz/regressions/fixed-a-window-over-a-literal-gives-the-rows.case",
        );
        let case = Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case");
        assert_eq!(refused_in_memory(&case), None);
    }

    #[test]
    fn only_the_three_refusals_of_a_replacement_for_its_lengths_settle_a_difference_of_engines() {
        for said in [
            "`default` input for `replace_strict` must have the same length as the input or have length 1",
            "`new` input for `replace` must have the same length as `old` or have length 1",
            "lengths don't match: argument 3 called 'default' for `replace_strict` have different lengths (3 != 2)",
        ] {
            assert!(is_a_refusal_of_the_lengths_of_a_replacement(said), "{said}");
        }
        // What Polars says of the lengths of any other function, or of a zip of unequal inputs, is
        // no refusal of a replacement, so a case that only that refuses is still a disagreement.
        for said in [
            "lengths don't match: cannot compare series of different lengths",
            "arguments of `fill_null` have different lengths (2 != 3)",
            "zip node received non-equal length inputs",
            "incomplete mapping specified for `replace_strict`",
        ] {
            assert!(
                !is_a_refusal_of_the_lengths_of_a_replacement(said),
                "{said}"
            );
        }
    }

    /// The kept case of a replacement of a scalar that the data leave a number of values of, and
    /// the same with a replacement after the refused subexpression, which the in-memory engine may
    /// refuse for itself.
    fn a_replacement_the_data_leave_fewer_values_of(more_after: bool) -> Case {
        let name = "by-in-memory-engine-a-replacement-of-one-value-broadcast-by-the-values-a-cast-leaves.case";
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/allowed_fuzz/regressions")
            .join(name);
        let mut text = String::from_utf8(std::fs::read(path).expect("a kept case")).expect("text");
        if more_after {
            let end = "}}}}]}}]}}}}]}";
            assert!(text.ends_with(end));
            let method = r#",{"entry":"Expr.replace","arguments":{"old":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["u"]}}},"methods":[]}},"new":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}}}"#;
            text.insert_str(text.len() - "]}}]}}}}]}".len(), method);
        }
        Case::decode(text.as_bytes()).expect("a case")
    }

    #[test]
    fn the_in_memory_engine_settles_a_replacement_the_data_leave_fewer_values_of() {
        let case = a_replacement_the_data_leave_fewer_values_of(false);
        let Verdict::Refuses(refused) = predict(&case).verdict else {
            panic!("the tables refuse the case");
        };
        let said = refused_in_memory_where_the_data_leave_fewer(&case, &refused)
            .expect("the in-memory engine refuses the item for the lengths of a replacement");
        assert!(said.contains("`replace_strict`"), "{said}");
    }

    #[test]
    fn a_replacement_elsewhere_in_the_item_settles_nothing_of_the_refused_part() {
        // The refused subexpression is the same; a replacement follows it, which the in-memory
        // engine refuses for its own lengths on the same rows, and which excuses nothing of
        // the subexpression.
        let case = a_replacement_the_data_leave_fewer_values_of(true);
        let Verdict::Refuses(refused) = predict(&case).verdict else {
            panic!("the tables refuse the case");
        };
        assert_eq!(
            refused_in_memory_where_the_data_leave_fewer(&case, &refused),
            None
        );
    }

    use dageist_catalog::allowed::Representative;
    use dageist_engine_contract::{Location, Segment};

    use super::super::observe::{SeenExpression, observe_checked};
    use super::super::predict::Traced;
    use super::*;

    /// The outcome of `text` and what was tallied while it was evaluated.
    fn evaluated_and_tallied(text: &'static str) -> (CaseOutcome, Vec<String>) {
        let case = Case::decode(text.as_bytes()).expect("a case");
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || {
                let outcome = AllowedTarget::new().evaluate(&case).expect("an outcome");
                (outcome, take_tally())
            })
            .expect("a thread")
            .join()
            .expect("the case is evaluated")
    }

    /// The text of a case of `a` as a `class`, which selects it followed by a call of the sample
    /// `entry` that draws with replacement and is given `parameter` as `size`.
    fn sample_case(class: &str, entry: &str, parameter: &str, size: &str) -> &'static str {
        let text = format!(
            r#"{{"a":"{class}","b":"Int8","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["a"]}}}}}},"methods":[{{"entry":"{entry}","arguments":{{"{parameter}":{{"expression":{{"root":{{"entry":"polars.lit","arguments":{{"value":{size}}}}},"methods":[]}}}},"with_replacement":{{"boolean":true}}}}}}]}}}}]}}}}}}}}]}}"#
        );
        Box::leak(text.into_boxed_str())
    }

    #[test]
    fn a_sample_past_what_is_asked_is_no_case_the_campaign_evaluates() {
        // On the three rows of the campaign's tables, 1,001 values with replacement (past 16 times
        // what the sample follows) and a fraction of 3.5 (past 3): were the guard not wired,
        // Polars would draw no more than that.
        for (class, entry) in [
            ("Int64", "Expr.sample"),
            ("List(Int64)", "Expr.list.sample"),
        ] {
            for (parameter, size) in [
                ("n", r#"{"integer":1001}"#),
                ("fraction", r#"{"float":3.5}"#),
            ] {
                let (outcome, tally) =
                    evaluated_and_tallied(sample_case(class, entry, parameter, size));
                assert_eq!(
                    outcome.kind(),
                    dageist_fuzz::OutcomeKind::Unsupported,
                    "{entry} {parameter}"
                );
                assert_eq!(
                    counted(&tally, "a sample that is no cell to run"),
                    Some(1),
                    "{entry} {parameter}: {tally:?}"
                );
                assert_eq!(
                    outcome.detail(),
                    Some(dageist_polars_fuzz::doc::SAMPLE_NOT_ASKED),
                    "{entry} {parameter}"
                );
            }
        }
    }

    /// The text of a case of `a` as an `Int64`, which selects `int_ranges` from 0 to `end`.
    fn range_case(end: &str) -> &'static str {
        let text = format!(
            r#"{{"a":"Int64","b":"Int8","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{{"expression":{{"root":{{"entry":"polars.int_ranges","arguments":{{"start":{{"expression":{{"root":{{"entry":"polars.lit","arguments":{{"value":{{"integer":0}}}}}},"methods":[]}}}},"end":{end}}}}},"methods":[]}}}}]}}}}}}}}]}}"#
        );
        Box::leak(text.into_boxed_str())
    }

    /// The sum of `a`, which the guard cannot read, and 40,000 values a row, just past what it
    /// holds on the three rows of the campaign's tables: were the guard not wired, Polars would
    /// make no more than 120,000 values of the second and a few of the first.
    const PAST: [&str; 2] = [
        r#"{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.sum","arguments":{}}]}}"#,
        r#"{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":40000}}},"methods":[]}}"#,
    ];

    #[test]
    fn a_range_past_what_is_asked_is_no_case_the_campaign_evaluates() {
        for end in PAST {
            let (outcome, tally) = evaluated_and_tallied(range_case(end));
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::Unsupported,
                "{end}"
            );
            assert_eq!(
                counted(&tally, "a range for each row that is no cell to run"),
                Some(1),
                "{end}: {tally:?}"
            );
            assert_eq!(
                outcome.detail(),
                Some(dageist_polars_fuzz::doc::RANGE_NOT_ASKED),
                "{end}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "a document whose ranges for each row can make more")]
    fn a_range_past_what_is_asked_is_never_observed() {
        // What `evaluate` accepts is all that is observed: a case past the bound that reached the
        // observation is a defect of the harness, and stops before Polars is asked.
        let case = Case::decode(range_case(PAST[1]).as_bytes()).expect("a case");
        let _ = observe_checked(&case);
    }

    /// The text of a case of `a` as an `Int64`, which selects `a` repeated by `by`.
    fn repeat_case(by: &str) -> &'static str {
        let text = format!(
            r#"{{"a":"Int64","b":"Int8","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["a"]}}}}}},"methods":[{{"entry":"Expr.repeat_by","arguments":{{"by":{by}}}}}]}}}}]}}}}}}}}]}}"#
        );
        Box::leak(text.into_boxed_str())
    }

    #[test]
    fn a_repeat_by_past_what_is_asked_is_no_case_the_campaign_evaluates() {
        for by in PAST_REPEATS {
            let (outcome, tally) = evaluated_and_tallied(repeat_case(by));
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::Unsupported,
                "{by}"
            );
            assert_eq!(
                counted(&tally, "a repeat_by that is no cell to run"),
                Some(1),
                "{by}: {tally:?}"
            );
            assert_eq!(
                outcome.detail(),
                Some(dageist_polars_fuzz::doc::REPEAT_NOT_ASKED),
                "{by}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "a document whose calls of `repeat_by` can make more")]
    fn a_repeat_by_past_what_is_asked_is_never_observed() {
        // As for a range: what `evaluate` accepts is all that is observed.
        let case = Case::decode(repeat_case(PAST_REPEATS[1]).as_bytes()).expect("a case");
        let _ = observe_checked(&case);
    }

    /// The text of a case of `a` as an `Int64`, which selects `a` followed by `method`.
    fn shape_case(method: &str) -> &'static str {
        let text = format!(
            r#"{{"a":"Int64","b":"Int8","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["a"]}}}}}},"methods":[{method}]}}}}]}}}}}}}}]}}"#
        );
        Box::leak(text.into_boxed_str())
    }

    #[test]
    fn a_shape_past_what_is_asked_is_no_case_the_campaign_evaluates() {
        for method in PAST_SHAPES {
            let (outcome, tally) = evaluated_and_tallied(shape_case(method));
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::Unsupported,
                "{method}"
            );
            assert_eq!(
                counted(&tally, "a reshape or a hist that is no cell to run"),
                Some(1),
                "{method}: {tally:?}"
            );
            assert_eq!(
                outcome.detail(),
                Some(dageist_polars_fuzz::doc::SHAPE_NOT_ASKED),
                "{method}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "makes the rows of a `reshape`")]
    fn a_shape_past_what_is_asked_is_never_observed() {
        // As for a range: what `evaluate` accepts is all that is observed.
        let case = Case::decode(shape_case(PAST_SHAPES[0]).as_bytes()).expect("a case");
        let _ = observe_checked(&case);
    }

    /// 3,334 rows of a zero dimension, and as many bins, which the three rows of the campaign's
    /// tables make 10,002 values, just past what the guard holds: were it not wired, Polars would
    /// refuse the values, or make a few thousand bins.
    const PAST_SHAPES: [&str; 2] = [
        r#"{"entry":"Expr.reshape","arguments":{"dimensions":{"list":[{"integer":3334},{"integer":0}]}}}"#,
        r#"{"entry":"Expr.hist","arguments":{"bin_count":{"integer":3334}}}"#,
    ];

    /// `a` times 1, which the guard cannot read, and 400,000 values a row, just past what it
    /// holds on the three rows of the campaign's tables: were the guard not wired, Polars would
    /// make no more than 1,200,000 values of the second and a few of the first.
    const PAST_REPEATS: [&str; 2] = [
        r#"{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.mul","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}}}}]}}"#,
        r#"{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":400000}}},"methods":[]}}"#,
    ];

    /// The target of the descriptor, admitting cases of up to `bytes` bytes.
    fn target_admitting(bytes: u64) -> AllowedTarget {
        AllowedTarget::described_by(
            &include_str!("descriptor.toml").replace("bytes = 65536", &format!("bytes = {bytes}")),
        )
    }

    #[test]
    fn a_case_longer_than_the_target_admits_is_drawn_again_and_never_made() {
        // The engine stops a run for an input over the ceiling, which would end a campaign after
        // hours of cases and lose what it found, so the target draws such a case again.
        let ceiling = 700;
        let target = target_admitting(ceiling);
        let (mut made, mut again, mut longest) = (0, 0, 0);
        for offset in 0..300_u64 {
            let entropy: Vec<u8> = (0..1024_u64)
                .map(|at| {
                    let mut mixed = (offset << 16 | at).wrapping_add(0x9e37_79b9_7f4a_7c15);
                    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    (mixed ^ (mixed >> 31)) as u8
                })
                .collect();
            match target.generate(&entropy).expect("a generation") {
                Generation::Generated(case) => {
                    longest = longest.max(case.encode().len() as u64);
                    made += 1;
                }
                Generation::Rejected(_) => again += 1,
            }
        }
        assert!(made > 20, "only {made} cases were made");
        assert!(again > 20, "only {again} cases were drawn again");
        assert!(longest <= ceiling, "a case of {longest} bytes was made");
        take_counts();
    }

    #[test]
    fn a_case_that_asks_extend_constant_for_millions_of_values_is_drawn_again_and_never_made() {
        // Polars builds the column of the count at once, so a count it reads of more than 70,000
        // values is never asked: the cases that draw one are drawn again.
        let target = AllowedTarget::new().with_focus(Focus::parse("extend_constant").unwrap());
        let (mut made, mut again) = (0, 0);
        for offset in 0..1500_u64 {
            let entropy: Vec<u8> = (0..1024_u64)
                .map(|at| {
                    let mut mixed = (offset << 16 | at).wrapping_add(0x9e37_79b9_7f4a_7c15);
                    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    (mixed ^ (mixed >> 31)) as u8
                })
                .collect();
            if let Generation::Generated(case) = target.generate(&entropy).expect("a generation") {
                assert!(!extension_is_past_what_is_asked(&case));
                made += 1;
            } else {
                again += 1;
            }
        }
        let tallied = take_counts();
        let counted = tallied
            .iter()
            .find(|(line, _)| line.contains("a count of extend_constant that is no cell to run"))
            .map(|(_, drawn)| *drawn);
        assert!(made > 20, "only {made} cases were made");
        assert!(again > 0);
        assert!(
            counted.is_some_and(|drawn| drawn > 0),
            "no case was drawn again for a count: {tallied:?}"
        );
    }

    fn counted(tally: &[String], what: &str) -> Option<u64> {
        tally
            .iter()
            .find(|line| line.contains(what))
            .and_then(|line| line.split_whitespace().next()?.parse().ok())
    }

    /// `f.dt.date()` as a filter: the tables refuse the date component of a `Boolean`,
    /// and Polars refuses the filter, for a predicate that is a `Date`: it never
    /// judged what the tables did.
    const FILTER_OF_DT_DATE_OF_A_BOOLEAN: &str = r#"{"a":"String","b":"Int32","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.filter","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[{"entry":"Expr.dt.date","arguments":{}}]}}]}}}}]}"#;

    /// A running sum of a null: refused by the tables and by Polars for it.
    const RUNNING_SUM_OF_A_NULL: &str = r#"{"a":"Int16","b":"Null","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null}}},"methods":[{"entry":"Expr.cum_sum","arguments":{}}]}}]}}}}]}"#;

    /// A filter of the integer 1: the rule that a predicate be a `Boolean` refuses it, and Polars
    /// does for the same reason.
    const FILTER_OF_AN_INTEGER: &str = r#"{"a":"Date","b":"Int8","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.filter","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1}}},"methods":[]}}]}}}}]}"#;

    /// A join on `k == true.min()`: the rule that a key be elementwise refuses it,
    /// and Polars refuses the join for a column that the other table lacks.
    const JOIN_KEY_OF_A_COLUMN_THE_OTHER_TABLE_LACKS: &str = r#"{"a":"UInt16","b":"Struct(x: Int64, y: String)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.join","arguments":{"other":{"table":"other"},"on":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[{"entry":"Expr.eq","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":true}}},"methods":[{"entry":"Expr.min","arguments":{}}]}}}}]}}]}}}}]}"#;

    #[test]
    fn a_refusal_by_both_for_different_reasons_is_counted_apart_from_agreement() {
        // The tables refuse the date component of a `Boolean` and Polars refuses the
        // filter for its predicate: both refuse, but Polars never judged what the
        // tables did, so the case is no agreement about that refusal.
        for text in [
            FILTER_OF_DT_DATE_OF_A_BOOLEAN,
            JOIN_KEY_OF_A_COLUMN_THE_OTHER_TABLE_LACKS,
        ] {
            let (outcome, tally) = evaluated_and_tallied(text);
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::ExpectedRejection,
                "{text}"
            );
            assert!(
                outcome
                    .detail()
                    .is_some_and(|detail| detail.starts_with("refused by both, for another reason")),
                "{:?}",
                outcome.detail()
            );
            assert_eq!(
                counted(&tally, "cases refused by both, for another reason"),
                Some(1),
                "{tally:?}"
            );
            assert_eq!(counted(&tally, "cases agreeing"), Some(0), "{tally:?}");
        }
    }

    /// A refusal by `rule`, and the refusal of Polars, as the target meets them.
    fn same_reason_for_rule(rule: &'static str, polars: &str) -> bool {
        use super::super::observe::Stage;
        use dageist_engine_contract::{Location, StepId};
        let location = Location::of_step(0, Some(StepId::new("s").expect("an identifier")));
        let refused = Refused {
            source: Source::Rule(rule),
            at: location.to_string(),
            location: location.clone(),
            stage: None,
            reason: "it cannot end here: the rule's own words".to_owned(),
            argument_unknown: false,
        };
        let refusal = Refusal {
            stage: Stage::Schema,
            at: location.to_string(),
            location: Some(location),
            reason: polars.to_owned(),
        };
        refused_for_the_same_reason(&refused, &refusal)
    }

    #[test]
    fn a_refusal_is_taken_for_the_calls_after_the_one_the_tables_cannot_be_asked_of() {
        let blind = "step \"s\", exprs item 1, the root, predicates item 1, method 1: the dtype of an argument is not known";
        // The call itself and the ones after it in the expression that holds it.
        for refused in [
            "step \"s\", exprs item 1, the root, predicates item 1, method 1",
            "step \"s\", exprs item 1, the root, predicates item 1, method 2",
        ] {
            assert!(
                is_a_later_method_of_the_expression(blind, refused),
                "{refused}"
            );
        }
        // One before it, one of another expression, and a root have none to be taken for.
        for refused in [
            "step \"s\", exprs item 1, the root, predicates item 1, method 0",
            "step \"s\", exprs item 2, the root, predicates item 1, method 2",
            "step \"s\", exprs item 1, the root, predicates item 1, the root",
        ] {
            assert!(
                !is_a_later_method_of_the_expression(blind, refused),
                "{refused}"
            );
        }
    }

    #[test]
    fn what_polars_says_of_the_element_rule_is_either_of_its_two_refusals() {
        // The engine says `pl.element()` is allowed only in a body, and Polars says it of an
        // `element` that has no body to be in (polars-error:
        // "`element` is not allowed in this context").
        let rule = "element-only-in-a-body";
        for polars in [
            "`pl.element()` is allowed only in a body, such as the `expr` of `list.eval` or the `aggregate_function` of `pivot`. Read a column with `pl.col` elsewhere.",
            "`element` is not allowed in this context",
        ] {
            assert!(same_reason_for_rule(rule, polars), "{polars}");
        }
        assert!(!same_reason_for_rule(
            rule,
            "cannot compare string with numeric type (i64)"
        ));
    }

    #[test]
    fn what_polars_says_of_the_other_rules_is_what_each_is_about() {
        for (rule, said) in [
            (
                "key-is-elementwise",
                "all join key expressions must be elementwise.",
            ),
            (
                "join-key-names-are-not-repeated",
                "joining with repeated key names; already joined on u and u",
            ),
            (
                "folded-function-is-no-join-key",
                "'alias' is not allowed in a join key, use 'with_columns' first",
            ),
            (
                "filter-predicate-is-boolean",
                "filter predicate must be of type `Boolean`, got `Int64`",
            ),
            (
                "condition-predicate-is-boolean",
                "invalid series dtype: expected `Boolean`, got `date` for series with name `b`",
            ),
        ] {
            assert!(same_reason_for_rule(rule, said), "{rule}");
            assert!(
                !same_reason_for_rule(rule, "`element` is not allowed in this context"),
                "{rule}"
            );
        }
        // Polars lets a running value stand in a pivot's aggregate, so it has no
        // words of its own to refuse it by: whatever it says, it is not the rule's.
        for polars in [
            "`pl.element()` is allowed only in a body, such as the `expr` of `list.eval` or the `aggregate_function` of `pivot`. Read a column with `pl.col` elsewhere.",
            "`element` is not allowed in this context",
            "all join key expressions must be elementwise.",
        ] {
            assert!(
                !same_reason_for_rule("pivot-aggregate-gives-one-value", polars),
                "{polars}"
            );
        }
    }

    #[test]
    fn a_refusal_by_both_for_the_same_reason_agrees() {
        // The tables and Polars refuse for the objection and the call that they
        // name, or for the rule's own words, whatever the dtypes and names quoted.
        for text in [RUNNING_SUM_OF_A_NULL, FILTER_OF_AN_INTEGER] {
            let (outcome, tally) = evaluated_and_tallied(text);
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::Evaluated,
                "{text}"
            );
            assert_eq!(counted(&tally, "cases agreeing"), Some(1), "{tally:?}");
            assert_eq!(
                counted(&tally, "cases refused by both, for another reason").unwrap_or(0),
                0,
                "{tally:?}"
            );
        }
    }

    #[test]
    fn a_probe_longer_than_an_outcome_may_say_is_still_an_outcome() {
        // The outcome of a case that the probe settles names the probe, which for a
        // deep case is longer than the fuzz contract admits of a detail. The case
        // is still one where the tables are stricter, and its outcome is a line.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "tests/allowed_fuzz/regressions/stricter-a-probe-longer-than-an-outcome-may-say.case",
        );
        let case = Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case");
        let outcome = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || AllowedTarget::new().evaluate(&case))
            .expect("a thread")
            .join()
            .expect("the case is evaluated")
            .expect("an outcome that meets the fuzz contract");
        assert_eq!(outcome.kind(), dageist_fuzz::OutcomeKind::ExpectedRejection);
        let detail = outcome.detail().expect("a detail");
        assert!(detail.starts_with(STRICTER_WHERE_UNEVALUATED), "{detail}");
        assert!(detail.len() <= 4096 && !detail.chars().any(char::is_control));
    }

    #[test]
    fn a_predicate_that_polars_drops_is_a_part_it_does_not_evaluate_and_no_limit() {
        // `when(f.clip(..)).then(a).when(..).then(a).otherwise(a)`: the values are one expression,
        // so Polars drops the predicates and never evaluates the clip of a `Boolean`, which the
        // tables refuse. The editor holds every subexpression to its types, so the tables are
        // stricter where Polars does not evaluate the subexpression, which is shown by the
        // case with the values made to differ, and no limit says Polars accepts it.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/allowed_fuzz/regressions/stricter-a-predicate-that-is-dropped.case");
        let case = Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case");
        let outcome = std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || AllowedTarget::new().evaluate(&case))
            .expect("a thread")
            .join()
            .expect("the case is evaluated")
            .expect("an outcome");
        assert_eq!(outcome.kind(), dageist_fuzz::OutcomeKind::ExpectedRejection);
        let detail = outcome.detail().expect("a detail");
        assert!(detail.starts_with(STRICTER_WHERE_UNEVALUATED), "{detail}");
    }

    #[test]
    fn a_prefix_polars_refuses_at_the_call_the_tables_could_not_be_asked_about_is_no_difference() {
        // `when(when(g + 1).then(a)).then(f).otherwise(a)`: the tables cannot say what a numeric
        // literal without an explicit dtype gives added to a string, and Polars refuses the sum at
        // schema resolution. The condition that holds it has the dtype of its values, and Polars
        // refuses it for the call the tables could not judge, which is not a dtype the tables got
        // wrong.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "tests/allowed_fuzz/regressions/fixed-a-prefix-refused-at-the-call-the-tables-could-not-be-asked-about.case",
        );
        let case = Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case");
        let observed = observe(&case);
        let prediction = predict(&case);
        assert!(matches!(prediction.verdict, Verdict::Undetermined(_)));
        assert_eq!(dtype_difference(&case, &prediction, &observed), None);
        // Polars refusing somewhere else, which the tables did not say they could not judge, is
        // one: the prefix is refused where the tables gave it a dtype.
        let mut elsewhere = observed.clone();
        let refusal = elsewhere.refusal.as_mut().expect("Polars refuses the case");
        refusal.at = "step \"s\", exprs item 1, method 1".to_owned();
        let difference = dtype_difference(&case, &prediction, &elsewhere).expect("a difference");
        assert!(difference.contains("Polars refuses it"), "{difference}");
        // And a refusal of the rows is no refusal of the schema the tables were asked about.
        let mut at_the_rows = observed;
        at_the_rows.refusal.as_mut().expect("a refusal").stage = Stage::Rows;
        assert!(dtype_difference(&case, &prediction, &at_the_rows).is_some());
    }

    /// A join whose two right keys are the one column `key`, beside left keys that Polars gives
    /// different dtypes: `array[f64, 2]` and `array[i64, 2]`, which the tables give the one class
    /// Array. One column of the other table cannot hold both.
    const TWO_KEYS_OF_DIFFERENT_DTYPES_SHARING_A_COLUMN: &str = r#"{"a":"Array(Int64, 2)","b":"Decimal(10, 2)","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.join","arguments":{"other":{"table":"other"},"left_on":{"list":[{"expression":{"root":{"entry":"polars.when","arguments":{"predicates":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["f"]}}},"methods":[{"entry":"Expr.le","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}}},{"entry":"Expr.erf","arguments":{}},{"entry":"Expr.is_not_null","arguments":{}}]}}]}}},"methods":[{"entry":"When.then","arguments":{"statement":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[{"entry":"Expr.cosh","arguments":{}},{"entry":"Expr.floordiv","arguments":{"other":{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"boolean":null}}},"methods":[]}}}},{"entry":"Expr.sinh","arguments":{}},{"entry":"Expr.truediv","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}}}]}}}}]}},{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}]},"right_on":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["key"]}}},"methods":[]}},{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["key"]}}},"methods":[]}}]}}}}]}"#;

    #[test]
    fn a_join_that_pairs_one_column_with_keys_of_different_dtypes_is_not_a_case_for_the_tables() {
        // Polars refuses the join, as it must, for no dtype of the column `key` fits both keys,
        // which the tables are not asked about.
        let (outcome, _) = evaluated_and_tallied(TWO_KEYS_OF_DIFFERENT_DTYPES_SHARING_A_COLUMN);
        assert_eq!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Unsupported,
            "{outcome:?}"
        );
    }

    /// A join of the two keys `a` and `k` with the one column `key`, as the left keys of the dtypes
    /// that `a` and `k` are: integers of the widths the two are.
    fn keys_sharing_a_column(first: &str, second: &str) -> &'static str {
        let key = |name: &str| {
            format!(
                r#"{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["{name}"]}}}}}},"methods":[]}}}}"#
            )
        };
        let text = format!(
            r#"{{"a":"Int32","b":"Date","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.join","arguments":{{"other":{{"table":"other"}},"left_on":{{"list":[{},{}]}},"right_on":{{"list":[{},{}]}}}}}}}}]}}"#,
            key(first),
            key(second),
            key("key"),
            key("key")
        );
        Box::leak(text.into_boxed_str())
    }

    #[test]
    fn a_join_that_pairs_one_column_with_integers_of_two_widths_is_compared() {
        // Polars joins an `Int32` and an `Int64` key with the one column, so there is nothing
        // that makes the case one the tables are not asked about.
        let (outcome, tally) = evaluated_and_tallied(keys_sharing_a_column("a", "k"));
        assert_ne!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Unsupported,
            "{outcome:?}"
        );
        assert!(counted(&tally, "share a column").is_none(), "{tally:?}");
    }

    #[test]
    fn a_join_that_pairs_one_column_with_keys_of_the_same_dtype_is_still_a_case() {
        // The same two keys, both the column `k`, paired with the one column `key`.
        let key = r#"{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[]}}"#;
        let bare = r#"{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["key"]}}},"methods":[]}}"#;
        let text = format!(
            r#"{{"a":"Date","b":"Date","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.join","arguments":{{"other":{{"table":"other"}},"left_on":{{"list":[{key},{key}]}},"right_on":{{"list":[{bare},{bare}]}}}}}}}}]}}"#
        );
        let text: &'static str = Box::leak(text.into_boxed_str());
        let (outcome, _) = evaluated_and_tallied(text);
        assert_ne!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Unsupported,
            "{outcome:?}"
        );
    }

    #[test]
    fn a_refusal_at_the_call_the_tables_could_not_judge_explains_only_the_prefixes_that_hold_it() {
        // Another item of the same step, which the tables gave a dtype and Polars refuses, is
        // refused where the call is not: the refusal at the call that the tables could not be
        // asked about explains the expression that holds it, and no other.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "tests/allowed_fuzz/regressions/fixed-a-prefix-refused-at-the-call-the-tables-could-not-be-asked-about.case",
        );
        let case = Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case");
        let mut observed = observe(&case);
        let mut prediction = predict(&case);
        let other = Location::of_step(0, Some(case.document.steps()[0].id().clone()))
            .then(Segment::Parameter("exprs".to_owned()))
            .then(Segment::Item(1));
        prediction.expressions.push(Traced {
            location: other.clone(),
            root: Some(Representative::Boolean),
            methods: Vec::new(),
        });
        observed.expressions.push(SeenExpression {
            location: other,
            root: Seen::Refused("another refusal".to_owned()),
            methods: Vec::new(),
        });
        let difference = dtype_difference(&case, &prediction, &observed).expect("a difference");
        assert!(difference.contains("exprs item 2"), "{difference}");
        assert!(difference.contains("another refusal"), "{difference}");
    }

    #[test]
    fn a_wrong_prediction_of_the_dtype_before_the_refused_call_is_a_disagreement() {
        // A probe stands a value in for what reaches the refused call, so a
        // wrong prediction of that dtype must not be hidden by it: it is found
        // as a difference of the dtypes of the case itself, whatever is probed.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "tests/allowed_fuzz/regressions/fixed-polars-evaluates-a-window-over-the-length-of-a-literal.case",
        );
        let case = Case::decode(&std::fs::read(path).expect("a kept case")).expect("a case");
        let observed = observe(&case);
        let right = predict(&case);
        assert_eq!(dtype_difference(&case, &right, &observed), None);
        let mut wrong = right.clone();
        for traced in &mut wrong.expressions {
            for held in &mut traced.methods {
                // The comparison gives a `Boolean`; say it gives integers.
                if *held == Some(Representative::Boolean) {
                    *held = Some(Representative::Int64);
                }
            }
        }
        let difference = dtype_difference(&case, &wrong, &observed).expect("a difference");
        assert!(difference.contains("Polars gives"), "{difference}");
    }
    /// `sort(by=k / b.diff(drop))`: the rule refuses a division by a count of two beside rows of
    /// three, and Polars refuses the key too, for it is not dropped: no call makes it a scalar.
    const A_COUNT_POLARS_REFUSES: &str = r#"{"a":"Date","b":"Int8","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.sort","arguments":{"by":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["k"]}}},"methods":[{"entry":"Expr.truediv","arguments":{"other":{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[{"entry":"Expr.diff","arguments":{"null_behavior":{"choice":"drop"}}}]}}}}]}}]}}}}]}"#;

    #[test]
    fn a_count_that_is_a_scalar_by_chance_is_stricter_by_design() {
        // `filter(b.drop_nulls().diff(drop) < 1)`: the count is a scalar on the sample's rows,
        // which a filter's predicate takes, and Polars refuses it for lengths on more rows.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/allowed_fuzz/regressions/by-design-a-count-of-one-by-chance-as-a-filter-predicate.case");
        let text: &'static str = Box::leak(
            std::fs::read_to_string(path)
                .expect("a kept case")
                .into_boxed_str(),
        );
        let (outcome, tally) = evaluated_and_tallied(text);
        assert_eq!(outcome.kind(), dageist_fuzz::OutcomeKind::ExpectedRejection);
        assert!(
            outcome
                .detail()
                .is_some_and(|detail| detail.starts_with(counts::STRICTER_BY_DESIGN)),
            "{outcome:?}"
        );
        assert_eq!(
            counted(&tally, "refused where a count is the rows by chance"),
            Some(1),
            "{tally:?}"
        );
        assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
    }

    #[test]
    fn a_count_that_polars_refuses_too_is_agreement_and_no_design() {
        // The same rule refusing a count that is not the rows, where Polars refuses it as well,
        // is a refusal both make: nothing is excused, and nothing is stricter by design.
        let (outcome, tally) = evaluated_and_tallied(A_COUNT_POLARS_REFUSES);
        assert_eq!(outcome.kind(), dageist_fuzz::OutcomeKind::Evaluated);
        assert_eq!(counted(&tally, "cases agreeing"), Some(1), "{tally:?}");
        assert_eq!(
            counted(&tally, "refused where a count is the rows by chance").unwrap_or(0),
            0,
            "{tally:?}"
        );
    }

    #[test]
    fn a_gather_beyond_the_rows_is_a_case_the_tables_do_not_cover() {
        // `select(g.gather(b))`: the tables measured a gather that gives a null for an index beyond
        // the rows, and Polars refuses the index that the rows of a table give it at execution. The
        // case is excused, and no disagreement.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/allowed_fuzz/regressions/uncovered-a-gather-index-out-of-bounds.case");
        let text: &'static str = Box::leak(
            std::fs::read_to_string(path)
                .expect("a kept case")
                .into_boxed_str(),
        );
        let (outcome, tally) = evaluated_and_tallied(text);
        assert_eq!(outcome.kind(), dageist_fuzz::OutcomeKind::ExpectedRejection);
        assert_eq!(counted(&tally, "excused by a limit"), Some(1), "{tally:?}");
        assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
    }

    #[test]
    fn a_sample_beyond_what_it_follows_is_a_case_the_tables_do_not_cover() {
        // `select(a.sample(n=4))` on three rows, and `select(a.list.sample(n=2))` over a list that
        // holds one value: the tables measured a sample drawn with replacement, which Polars
        // refuses when the sample is not drawn so and it follows fewer values. The case is excused,
        // and no disagreement.
        for name in [
            "uncovered-a-sample-beyond-what-it-follows.case",
            "uncovered-a-sample-beyond-what-it-follows--in-a-list-sample.case",
        ] {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/allowed_fuzz/regressions")
                .join(name);
            let text: &'static str = Box::leak(
                std::fs::read_to_string(path)
                    .expect("a kept case")
                    .into_boxed_str(),
            );
            let (outcome, tally) = evaluated_and_tallied(text);
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::ExpectedRejection,
                "{name}"
            );
            assert_eq!(
                counted(&tally, "excused by a limit"),
                Some(1),
                "{name}: {tally:?}"
            );
            assert_eq!(
                counted(&tally, "disagreeing").unwrap_or(0),
                0,
                "{name}: {tally:?}"
            );
        }
    }

    #[test]
    fn an_element_the_receiver_cannot_take_is_a_case_the_tables_do_not_cover() {
        // `select(lit("0", Float32).index_of(lit(1.5)))`: Polars casts the element to the dtype of
        // the values it follows without a loss and refuses a float literal without an explicit
        // dtype beside any dtype but `Float64`; the tables read the float as the dtype of the
        // values.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "tests/allowed_fuzz/regressions/uncovered-an-element-the-receiver-cannot-take.case",
        );
        let text: &'static str = Box::leak(
            std::fs::read_to_string(path)
                .expect("a kept case")
                .into_boxed_str(),
        );
        let (outcome, tally) = evaluated_and_tallied(text);
        assert_eq!(outcome.kind(), dageist_fuzz::OutcomeKind::ExpectedRejection);
        assert_eq!(counted(&tally, "excused by a limit"), Some(1), "{tally:?}");
        assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
    }

    /// The case `select(a.struct.field(name))` on a column `a` of the struct that `fields` write.
    fn reads_a_field(fields: &str, name: &str) -> &'static str {
        let text = format!(
            r#"{{"a":"Struct(x: Int64, y: String)","a_struct":{fields},"b":"Int8","revision":5}}
{{"version":1,"steps":[{{"id":"s","call":{{"entry":"LazyFrame.select","arguments":{{"exprs":{{"list":[{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["a"]}}}}}},"methods":[{{"entry":"Expr.struct.field","arguments":{{"name":{{"field":"{name}"}}}}}}]}}}}]}}}}}}}}]}}"#
        );
        Box::leak(text.into_boxed_str())
    }

    #[test]
    fn a_field_read_of_a_struct_column_of_the_fields_a_case_names_is_checked_against_polars() {
        // Polars is given a column `a` whose fields are the ones the case names, so what it says of
        // the read is what it says of that struct, and the walk says the same: the dtype of the
        // field.
        for (fields, name) in [
            (r#"[["k","Int64"],["s","String"]]"#, "s"),
            (r#"[["only","Boolean"]]"#, "only"),
            (r#"[["k","Int64"],["l","List(String)"]]"#, "l"),
            (
                r#"[["k","Int64"],["n",[["p","Date"],["q","Float32"]]]]"#,
                "n",
            ),
        ] {
            let (outcome, tally) = evaluated_and_tallied(reads_a_field(fields, name));
            assert_eq!(
                outcome.kind(),
                dageist_fuzz::OutcomeKind::Evaluated,
                "{fields} {name}: {outcome:?}"
            );
            assert_eq!(
                counted(&tally, "cases agreeing"),
                Some(1),
                "{fields} {name}: {tally:?}"
            );
            assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
        }
    }

    #[test]
    fn a_name_that_is_no_field_of_the_struct_a_case_names_is_refused_by_both() {
        // `x` is a field of the struct the tables measured and of no struct here: the rule names
        // the fields, Polars the name it did not find, and they refuse it for the same
        // reason.
        let (outcome, tally) = evaluated_and_tallied(reads_a_field(r#"[["k","Int64"]]"#, "x"));
        assert_eq!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Evaluated,
            "{outcome:?}"
        );
        assert_eq!(counted(&tally, "cases agreeing"), Some(1), "{tally:?}");
        assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
        let (outcome, tally) = evaluated_and_tallied(reads_a_field(r#"[["k","Int64"]]"#, "k"));
        assert_eq!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Evaluated,
            "{outcome:?}"
        );
        assert_eq!(counted(&tally, "cases agreeing"), Some(1), "{tally:?}");
    }

    /// A join whose right key is a struct made of three columns and renamed so that two of its
    /// fields are named alike, which Polars gives a dtype in its schema that no column can have.
    const A_KEY_OF_FIELDS_NAMED_ALIKE: &str = r#"{"a":"Array(UInt64, 2)","b":"Float32","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.join","arguments":{"other":{"table":"other"},"left_on":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["key"]}}},"methods":[]}}]},"right_on":{"list":[{"expression":{"root":{"entry":"polars.struct","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["ra"]}}},"methods":[]}},{"expression":{"root":{"entry":"polars.lit","arguments":{"value":{"integer":1},"dtype":{"dtype":"UInt64"}}},"methods":[]}},{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["rk"]}}},"methods":[]}}]}}},"methods":[{"entry":"Expr.struct.rename_fields","arguments":{"names":{"list":[{"string":"rk"},{"string":"rk"},{"string":"c"}]}}}]}}]},"how":{"choice":"right"},"nulls_equal":{"boolean":true},"coalesce":{"boolean":null},"force_parallel":{"boolean":false}}}}]}"#;

    #[test]
    fn a_join_key_of_fields_named_alike_is_no_case_for_the_tables_and_ends_no_campaign() {
        // The other table's key column is made of the dtype the key has, and Polars cannot make a
        // column of a struct whose fields share a name: that is no refusal of the tables to check.
        let (outcome, tally) = evaluated_and_tallied(A_KEY_OF_FIELDS_NAMED_ALIKE);
        assert_eq!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Unsupported,
            "{outcome:?}"
        );
        assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
    }

    #[test]
    fn a_refusal_inside_an_expression_the_tables_could_not_end_explains_a_prefix_and_no_other() {
        let why = "step \"s\", exprs item 1: whether the expression may end in its context is not known: the dtype the arguments decide is not known";
        assert!(
            is_inside_an_expression_that_may_not_end_for_all_the_tables_know(
                why,
                "step \"s\", exprs item 1, the root"
            )
        );
        assert!(
            is_inside_an_expression_that_may_not_end_for_all_the_tables_know(
                why,
                "step \"s\", exprs item 1, method 3"
            )
        );
        // Another item, another location of the same one, and another reason are no explanation.
        for refused in [
            "step \"s\", exprs item 2, the root",
            "step \"s\", exprs item 12, the root",
            "step \"s\", exprs item 1",
        ] {
            assert!(
                !is_inside_an_expression_that_may_not_end_for_all_the_tables_know(why, refused),
                "{refused}"
            );
        }
        assert!(
            !is_inside_an_expression_that_may_not_end_for_all_the_tables_know(
                "step \"s\", exprs item 1: a count that may not end",
                "step \"s\", exprs item 1, the root"
            )
        );
    }

    #[test]
    fn a_struct_column_with_no_fields_is_run_as_a_struct_column_and_is_judged() {
        let text = r#"{"a":"Struct(x: Int64, y: String)","a_struct":[],"b":"Int8","revision":5}
{"version":1,"steps":[{"id":"s","call":{"entry":"LazyFrame.select","arguments":{"exprs":{"list":[{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[{"entry":"Expr.is_null","arguments":{}}]}}]}}}}]}"#;
        let (outcome, tally) = evaluated_and_tallied(text);
        assert_eq!(
            outcome.kind(),
            dageist_fuzz::OutcomeKind::Evaluated,
            "{outcome:?}"
        );
        assert_eq!(counted(&tally, "disagreeing").unwrap_or(0), 0, "{tally:?}");
    }
}
