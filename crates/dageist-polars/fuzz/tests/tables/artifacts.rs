//! The committed tables are what Polars gives.
//!
//! The test runs every combination, as `format.txt` of the folder says, writes the files of the
//! tables from them and compares these with the committed files under `api/catalogue/`. With
//! `DAGEIST_REFRESH_TABLES` set it writes them instead, and the combinations that changed to
//! `tmp/table-changes.txt`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use dageist_catalog::allowed::table::{ContextLine, CountLine, DtypeLine, OptionLine, Outcome};
use dageist_catalog::allowed::text_form::{self, Table};
use dageist_engine_contract::Rule;
use dageist_engine_contract::Stage;

use super::folder::{self, Difference, Report};
use super::generate::{Generated, generate};
use super::write::{self, Combinations};

/// Set to rewrite the tables instead of checking them.
const REFRESH: &str = "DAGEIST_REFRESH_TABLES";

/// The command that writes the tables again, in the profile that builds Polars as its release does.
const REFRESH_COMMAND: &str = "DAGEIST_REFRESH_TABLES=1 cargo test --offline --locked --profile measure \
     -p dageist-polars-fuzz --test tables allowed::tests::artifacts";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The release `vendor/polars` is pinned to.
pub(super) struct Release {
    /// The tag of the Python Polars release, such as `py-2.2.0`.
    tag: String,
    /// The commit the tag names.
    commit: String,
}

/// What `git` prints for `arguments` in `vendor/polars`.
fn polars_git(arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root().join("vendor/polars"))
        .args(arguments)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "`git {}` runs in vendor/polars, which is pinned to a release tag",
        arguments.join(" ")
    );
    String::from_utf8(output.stdout)
        .expect("git prints UTF-8")
        .trim()
        .to_owned()
}

/// The tag and the commit of `vendor/polars`. The checkout is at the tag
/// exactly, as it is pinned to a release, so the tag does not change from run
/// to run.
fn release() -> Release {
    Release {
        tag: polars_git(&["describe", "--tags", "--exact-match"]),
        commit: polars_git(&["rev-parse", "HEAD"]),
    }
}

/// How many combinations were allowed, and how many Polars refused at each
/// stage.
#[derive(Default)]
pub(super) struct Counts {
    pub allowed: usize,
    pub schema: usize,
    pub rows: usize,
    pub empty: usize,
}

impl Counts {
    pub(super) fn of<'a>(outcomes: impl IntoIterator<Item = &'a Outcome>) -> Self {
        let mut counts = Self::default();
        for outcome in outcomes {
            match outcome {
                Outcome::Allowed(_) => counts.allowed += 1,
                Outcome::Refused(reason) => match reason.stage {
                    Stage::SchemaResolution => counts.schema += 1,
                    Stage::Execution => counts.rows += 1,
                    Stage::EmptyExecution => counts.empty += 1,
                },
            }
        }
        counts
    }

    fn summary(&self) -> String {
        format!(
            "{} combinations: {} allowed; {} refused when Polars resolved the schema, {} when it \
             ran the rows, {} when it ran the empty table.",
            self.allowed + self.schema + self.rows + self.empty,
            self.allowed,
            self.schema,
            self.rows,
            self.empty
        )
    }
}

/// The entries that are measured on rows of their own, as the description names them.
const OWN_ROWS_SAID: [&str; 4] = [
    "Where Polars refuses a dtype of an entry on the three rows, the entry is measured on rows of",
    "its own: `str.json_decode` on the JSON `null`, `interpolate` on a column with no null,",
    "`item` on the first value of the column, which is one value on each table, the empty one too,",
    "`list.item` on lists of one value, and `interpolate_by` by a key with no null.",
];

/// The text of `format.txt`: what the tables were made of, the form of their files and what the
/// combinations of each table are.
fn description(release: &Release) -> String {
    let text =
        |lines: &[&str]| -> Vec<String> { lines.iter().map(|line| (*line).to_owned()).collect() };
    let mut lines = vec![
        "The tables of allowed combinations".to_owned(),
        String::new(),
        format!(
            "Polars: the release {} at the commit {} of vendor/polars.",
            release.tag, release.commit
        ),
    ];
    lines.extend(text(&[
        "Generated from the catalogue and Polars by the `tables` target of `dageist-polars-fuzz`,",
        "`allowed::tests::artifacts::the_committed_tables_are_what_polars_gives`, with Polars on",
        "one thread, so that a reason that depends on which of two failures comes first is the",
        "same every time, in the Cargo profile `measure`, which builds Polars as its release",
        "does: optimised, without debug assertions or overflow checks. Do not edit.",
        "To refresh after a change of the catalogue or of Polars:",
    ]));
    lines.push(format!(
        "  {REFRESH}=1 cargo test --offline --locked --profile measure -p dageist-polars-fuzz \\"
    ));
    lines.extend(text(&[
        "    --test tables allowed::tests::artifacts",
        "See .agents/skills/dageist-catalogue/references/refresh-the-tables.md.",
        "",
        "THE FORM OF THE FILES",
        "",
        "A combination is one line of text with fields separated by ` | `, the last of them free",
        "text. `counts.txt` has one line for each combination of the counts. The folders `dtypes/`,",
        "`contexts/` and `options/` have one file for each entry, whose lines each stand for many",
        "combinations. In these files, a line that starts with `= ` heads a block, and the lines",
        "below it, up to the next head, belong to it. The lines of a block are sorted.",
        "",
        "  dtypes/<entry>.txt",
        "    = parameter | receivers | arguments",
        "    set of receivers | set of arguments | outcome",
        "    Each receiver of the set, beside each argument of the set, has the outcome.",
        "",
        "  options/<entry>.txt",
        "    = receivers",
        "    set of receivers | options | outcome",
        "    Each receiver of the set, with the options, has the outcome.",
        "",
        "  contexts/<entry>.txt",
        "    = entry, with its form | receiver | argument | contexts",
        "    set of contexts | expression_end | rules | outcome",
        "    Each context of the set has the outcome. An expression_end of `both` is that of",
        "    `continues` and that of `ends`.",
        "",
        "The head of a block names its classes: `-` for no class; `measured`, `measured+core` or",
        "`all`, the lists of classes that a method is measured on, with `-, ` before where the",
        "block has lines with no class too; or else a set of the classes. `classes.txt` lists the",
        "classes of each list and the contexts as they were measured, so the files say the same",
        "combinations when the catalogue measures more. A new class or context joins a list there",
        "and changes no head. A set of classes is `*`, every class of its head; `* - ` and the",
        "classes that it leaves out; or the classes themselves, a space between two. A class is",
        "written without its parameters, such as `Int64`, `DatetimeZoned`, `Duration`, `Decimal`,",
        "`Struct`, `List(String)` and `Array(Int8)`. `Int*`, `UInt*` and `Float*` stand for the",
        "integers of one sign and the floats, `List(Int*)` and `Array(Float*)` for the lists and",
        "arrays of them, and `List(*)` and `Array(*)` for every list and array, each for those of",
        "the classes of the head. A set of contexts is written likewise, `; ` between two names, and",
        "`*` there stands for the contexts that `classes.txt` lists.",
        "",
        "In an outcome of `dtypes/` and `options/`, `{R}` stands for the receiver's class as the",
        "tables write it, such as `Datetime(us)`, and `{r}` for the same class as Polars' messages",
        "write it, such as `datetime[\u{3bc}s]`; `{A}` and `{a}` stand for the argument's class.",
        "",
        "THE OUTCOMES",
        "",
        "An outcome is `allowed <dtype of the result> <one|many>` (`-` for a step), or",
        "`refused <stage>: <Polars' reason>`. A combination is allowed only when Polars resolved",
        "its schema, ran it on three rows that include a null, or on the rows of its own that",
        "are named below, and ran it on a table with no rows.",
        "The stage is where Polars refused it: `schema`; `rows`, when the schema resolved and",
        "the rows were refused; or `empty`, when only the table with no rows was. `one` is a",
        "value for the three rows together, `many` any other number. A reason is Polars' message",
        "up to its first blank line, on one line.",
        "",
    ]));
    lines.extend(text(&OWN_ROWS_SAID));
    lines.extend(text(&[
        "",
        "THE DTYPE TABLE",
        "",
        "A combination is: entry | parameter | receiver | argument | outcome.",
        "",
        "An expression method is run in `select` on a column `a` of the receiver dtype. With",
        "`-` for the parameter and the argument, every parameter is at its default. Otherwise",
        "the parameter is given a column `b` of the argument dtype, or, where Polars takes one",
        "value only (`shift`'s `n` and `fill_value`), the number 1 of that dtype, but that the first",
        "value of a column of the argument dtype stands for the element that `count_matches` counts",
        "after a `List` or an `Array` of `Struct`, for the fill of `shift` after one or of one, and",
        "for a null after one. The others are at",
        "their defaults. A body, such as the `expr` of `list.eval` or `arr.eval`, is `element()` in every",
        "combination of every table, and has no lines of its own. The `predicate` of `list.filter`",
        "is `element().is_not_null()`, and the `expr` of `cumulative_eval`, which Polars takes a",
        "scalar for, `element().last()`. `over` is given `partition_by`",
        "unless that or `order_by` is the parameter, each of which it takes alone, and",
        "`*more_exprs` extends `partition_by`. A",
        "cast is given the dtype of its receiver and a reinterpretation `signed=true`. A",
        "replacement is given what it replaces and",
        "what replaces it, a column `a` of the receiver's dtype for the one that is not tested,",
        "and a strict one a default, `a` where `old` is tested and `b` otherwise, so that a value",
        "it does not list is not refused; an interval is given `a` for the bound that is not",
        "tested. The columns hold three rows: a value, a null and a value. String is a duration in",
        "days, such as `1d`.",
        "",
        "THE CONTEXT TABLE",
        "",
        "A combination is: entry | context | expression_end | receiver | argument | rules | outcome.",
        "",
        "An entry that is not a step stands in a context: a position of a step that holds an",
        "expression, such as `select`, or such a position inside another expression, such as",
        "`select > over.order_by`. Each entry in each context has two combinations, one for each",
        "`expression_end`:",
        "",
        "  continues: the expression goes on from the entry, with the neutral continuation the context",
        "    needs, and the line says whether the entry may stand there at all. The continuation",
        "    is `.is_not_null()` where a `Boolean` is required (a filter's predicate, what a",
        "    condition gives in a filter, a condition's predicate), a cast to the dtype of the",
        "    other table's key (`Int64`) for the whole expression in a join key, `.first()`",
        "    for the whole expression in a pivot's aggregate, and `.is_not_null().all()` for the",
        "    whole expression in a `having`. Where the context needs nothing,",
        "    nothing follows. Polars refusing the entry however it goes on, as it refuses a window",
        "    in a join key, makes the entry unable to stand.",
        "  ends: the expression ends at the entry as it is, and the line says whether the entry may end",
        "    an expression there. A `Boolean` is required of an expression that ends in a filter, so an",
        "    entry that gives something else may stand there, followed by what makes a `Boolean`,",
        "    though it may not end the expression.",
        "",
        "A method is measured on the receiver and argument dtypes that fit it best, the first",
        "that runs in the dtype table (`Int64` first), and, where the expression ends in a context that",
        "needs a `Boolean`, one that gives a `Boolean` if there is one. A method that takes an",
        "option in place of a parameter, as a fill takes a strategy in place of a value, has the",
        "lines of each word of it besides, the entry written with the form, such as",
        "`Expr.fill_null[strategy=forward]`, for Polars calls a fill by `zero` elementwise and by",
        "`forward` not. A reinterpretation is measured with `signed=true`, which every number",
        "takes, and `dtype` stands alike in every place, as it is elementwise whatever it is given.",
        "A sample is drawn with replacement, which a table of no rows does not refuse, and a count",
        "or a fraction of it stands alike in every place.",
        "`drop_nulls` and `drop_nans` are measured on a column with no null, for",
        "how many values a column that holds one gives is for the rows to say. The result of an allowed",
        "method is what it gives on its own. `col` and `lit` are measured, where the expression ends and",
        "a `Boolean` is needed, on a `Boolean` column and literal, and on a column of integers",
        "and the literal `1` otherwise. `interpolate` is measured there on a `Boolean` column by",
        "`method=nearest`, which keeps it. Where the expression ends in a join key, the other table's key",
        "has the dtype the key has. `join_right` is evaluated against the other table, whose",
        "columns are named differently from the left table's; `pivot_aggregate` starts from",
        "`element()`, and a method's arguments there are nulls of their dtype. `group_key`,",
        "`aggregate` and `having` are the keys of `group_by` on the column `k`, the aggregates of",
        "`agg` and the predicates of `having`, the last two evaluated on the rows of each group: an",
        "entry that aggregates gives one value for each group, and `many` there is a list of values",
        "for each group, of the dtype the line gives. A `having` needs one value for each group.",
        "",
        "THE OPTION TABLE",
        "",
        "A combination is: entry | receiver | options | outcome.",
        "",
        "The options are the flags and the choices of an entry, and the dtype a call is given.",
        "An entry with one option has a line for each value of it; an entry with more has a",
        "line for each pair of options and each pair of their values, so options that interact",
        "are all covered. A call that needs a dtype, as a cast needs the one it gives, has a line",
        "for each dtype alone and with each value that is not the default of each other option.",
        "A dtype is written as the tables write it, and may hold a comma, as `Datetime(us, UTC)`",
        "does. A flag is `true`, `false`, or `unset` where Polars decides, and has no `unset`",
        "where another option is given in place of it. A method is run in",
        "`select` on a column of each receiver dtype, with the options it needs to mean anything:",
        "`over` is given `partition_by` and `order_by`, and an option that is given in place of",
        "another parameter, as a fill's strategy is in place of its value, is run without it.",
        "An option given in place of another option, as a reinterpretation's `dtype` is in place",
        "of its `signed`, is a line of its own for each value and is not paired with it.",
        "A step is run on the sample table, with what it needs: a join on `u`, a pivot of `a` by",
        "`g`, a rename of `a`, a sort by `a`.",
        "",
        "THE TABLE OF COUNTS",
        "",
        "A combination is: context | count | outcome, with no block: `counts.txt` holds one line",
        "for each.",
        "",
        "The context table measures each entry as it gives its values. How many values an expression",
        "gives is not an entry's alone, for a method that follows a count keeps it, so this table",
        "measures the counts: an expression that ends in a context and gives one value, as many values",
        "as the table has rows, or another number of them, which the data or the arguments",
        "decide. The columns hold three rows, and the other number is the first two of them.",
        "Where the place needs a `Boolean`, the values are those of a `Boolean` column; in a",
        "join key the other table's key has the dtype the key has; and in a pivot's aggregate",
        "they are the values of a group. The outcome is `allowed -`, or",
        "`refused <stage>: <Polars' reason>`.",
        "",
        "THE RULES",
        "",
        "The rules field of the context table names the rules that govern the combination, which",
        "dageist holds and Polars does not. The outcome is Polars' alone, whatever the rules say.",
        "The rules are:",
    ]));
    lines.extend(Rule::ALL.iter().map(|rule| {
        format!(
            "  {}: {}",
            rule.name(),
            dageist_catalog::allowed::rule_statement(*rule)
        )
    }));
    lines
        .iter()
        .map(|line| format!("# {line}").trim_end().to_owned() + "\n")
        .collect()
}

/// The combinations of the generated tables, each as its line of text.
pub(super) fn combinations(generated: &Generated) -> Combinations {
    let mut combinations = Combinations {
        dtypes: generated.dtypes.iter().map(DtypeLine::render).collect(),
        contexts: generated.contexts.iter().map(ContextLine::render).collect(),
        options: generated.options.iter().map(OptionLine::render).collect(),
        counts: generated.counts.iter().map(CountLine::render).collect(),
    };
    combinations.sort();
    combinations
}

/// What Polars did with a combination of `table`.
fn outcome_of(table: Table, line: &str) -> Outcome {
    let read = match table {
        Table::Dtypes => DtypeLine::parse(line).map(|line| line.outcome),
        Table::Contexts => ContextLine::parse(line).map(|line| line.outcome),
        Table::Options => OptionLine::parse(line).map(|line| line.outcome),
        Table::Counts => CountLine::parse(line).map(|line| line.outcome),
    };
    read.unwrap_or_else(|problem| panic!("{line:?} does not read: {problem}"))
}

/// Prints how many combinations of each table are allowed and refused, which the files do not
/// hold, for each refresh changes them.
fn print_counts(combinations: &Combinations) {
    for table in Table::ALL {
        let outcomes: Vec<Outcome> = combinations
            .of(table)
            .iter()
            .map(|line| outcome_of(table, line))
            .collect();
        eprintln!("{}: {}", table.name(), Counts::of(&outcomes).summary());
    }
}

/// Set in the process that measures, to the directory it writes the tables to.
const OUT: &str = "DAGEIST_TABLES_OUT";

/// Makes the files of the tables in a process of its own that runs Polars on one thread.
///
/// Polars runs the two sides of some operations in parallel and reports the
/// failure that comes first, so a comparison of a `Struct` with another dtype
/// gives one of two reasons from run to run. On one thread it gives the same
/// every time. The pool of threads is fixed when Polars first uses it, which
/// the tests of other modules may have done in this process already, so the
/// measuring is done in a new one.
fn made_by_one_thread() -> BTreeMap<String, String> {
    let dir = std::env::temp_dir().join(format!("dageist-tables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory for the tables");
    let status = Command::new(std::env::current_exe().expect("the test program"))
        .args([
            "--exact",
            "allowed::tests::artifacts::measure_for_the_tables",
            "--test-threads=1",
        ])
        .env(OUT, &dir)
        .env("POLARS_MAX_THREADS", "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("the test program runs");
    assert!(status.success(), "measuring the tables failed");
    let made = text_form::read_folder(&dir).expect("measuring wrote the tables");
    assert!(
        made.contains_key(text_form::FORMAT_FILE),
        "measuring wrote no tables"
    );
    std::fs::remove_dir_all(&dir).expect("the directory of the tables is removed");
    made
}

/// Measures the tables and writes their files to the directory `OUT` names. It does
/// nothing without it: the test above runs it in a process of its own.
#[test]
fn measure_for_the_tables() {
    let Some(dir) = std::env::var_os(OUT) else {
        return;
    };
    let generated = generate();
    let made = write::files(&combinations(&generated), description(&release()));
    folder::write(&PathBuf::from(dir), &made).expect("the tables are written");
}

/// The combinations that are not as the committed files had them, written to
/// `tmp/table-changes.txt`, one line for each, after each place of those files that does not read
/// and each combination that two of their lines hold.
fn report_changes(committed: &BTreeMap<String, String>, made: &Combinations) {
    let tmp = root().join("tmp");
    std::fs::create_dir_all(&tmp).expect("the folder of working material");
    let path = tmp.join("table-changes.txt");
    let report = Report::of(committed, made);
    let text: String = report.lines().map(|line| line + "\n").collect();
    std::fs::write(&path, text).expect("the changes are written");
    eprintln!(
        "combinations changed: {}; places of the committed files that do not read: {}; \
         combinations that two lines hold: {}; see {}",
        report.changes.len(),
        report.unread.len(),
        report.twice.len(),
        path.display()
    );
}

#[test]
fn the_committed_tables_are_what_polars_gives() {
    let started = Instant::now();
    let made = made_by_one_thread();
    eprintln!("the tables took {:.1?} to make", started.elapsed());
    let folder = root().join("api/catalogue");
    let committed = text_form::read_folder(&folder).expect("the folder of the tables reads");
    let combinations = Combinations::read(&made).expect("what was made reads");
    if std::env::var_os(REFRESH).is_some() {
        // A debug build checks what a release build does not, so it measures another Polars.
        if cfg!(debug_assertions) {
            panic!(
                "the tables are measured as Polars' release runs, in a build without debug \
                 assertions: {REFRESH_COMMAND}"
            );
        }
        report_changes(&committed, &combinations);
        folder::write(&folder, &made).expect("the tables are written");
        print_counts(&combinations);
        return;
    }
    let difference = Difference::between(&made, &committed);
    if !difference.is_empty() {
        let lines = Report::of(&committed, &combinations)
            .lines()
            .take(16)
            .collect::<Vec<_>>()
            .join("\n");
        panic!(
            "api/catalogue is not what Polars gives for the catalogue now. Refresh it with: \
             {REFRESH_COMMAND}\n{difference}{lines}"
        );
    }
}
