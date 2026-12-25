//! The committed tables are what Polars gives.
//!
//! The test runs every combination, as the tables' headers say, and compares the output with the
//! committed artifacts under `api/catalogue/`. With `DAGEIST_REFRESH_TABLES` set it writes them
//! instead.

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use dageist_catalog::allowed::table::{self, Outcome};
use dageist_engine_contract::Rule;
use dageist_engine_contract::Stage;

use super::generate::{Generated, generate};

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

fn header(
    title: &str,
    release: &Release,
    counts: &Counts,
    format: &[String],
    rows: RowsSaid,
) -> String {
    let mut lines = vec![
        format!("# {title}"),
        "#".to_owned(),
        format!(
            "# Polars: the release {} at the commit {} of vendor/polars.",
            release.tag, release.commit
        ),
        "# Generated from the catalogue and Polars by the `tables` target of `dageist-polars-fuzz`,"
            .to_owned(),
        "# `allowed::tests::artifacts::the_committed_tables_are_what_polars_gives`, with Polars on"
            .to_owned(),
        "# one thread, so that a reason that depends on which of two failures comes first is the"
            .to_owned(),
        "# same every time, in the Cargo profile `measure`, which builds Polars as its release"
            .to_owned(),
        "# does: optimised, without debug assertions or overflow checks. Do not edit.".to_owned(),
        "# To refresh after a change of the catalogue or of Polars:".to_owned(),
        format!(
            "#   {REFRESH}=1 cargo test --offline --locked --profile measure -p dageist-polars-fuzz \\"
        ),
        "#     --test tables allowed::tests::artifacts".to_owned(),
        "# See .agents/skills/dageist-catalogue/references/refresh-the-tables.md.".to_owned(),
        "#".to_owned(),
    ];
    lines.extend(
        format
            .iter()
            .map(|line| format!("# {line}").trim_end().to_owned()),
    );
    lines.extend([
        "#".to_owned(),
        "# An outcome is `allowed <dtype of the result> <one|many>` (`-` for a step), or"
            .to_owned(),
        "# `refused <stage>: <Polars' reason>`. A combination is allowed only when Polars resolved"
            .to_owned(),
    ]);
    let ran_on: &[&str] = match rows {
        RowsSaid::Sample => &[
            "# its schema, ran it on three rows that include a null, and ran it on a table with no rows.",
        ],
        RowsSaid::Own => &[
            "# its schema, ran it on three rows that include a null, or on the rows of its own that the",
            "# format above names, and ran it on a table with no rows.",
        ],
    };
    lines.extend(ran_on.iter().map(|line| (*line).to_owned()));
    lines.extend([
        "# The stage is where Polars refused it: `schema`; `rows`, when the schema resolved and"
            .to_owned(),
        "# the rows were refused; or `empty`, when only the table with no rows was. `one` is a"
            .to_owned(),
        "# value for the three rows together, `many` any other number. A reason is Polars' message"
            .to_owned(),
        "# up to its first blank line, on one line.".to_owned(),
        "#".to_owned(),
        format!("# {}", counts.summary()),
        "#".to_owned(),
    ]);
    lines.join("\n")
}

/// The rows that the header of a table says a combination was run on.
#[derive(Clone, Copy)]
enum RowsSaid {
    /// The rows of the sample alone.
    Sample,
    /// The rows of the sample, or those that an entry names of its own, which the header's format
    /// lists as [`OWN_ROWS_SAID`].
    Own,
}

/// The entries that are measured on rows of their own, as the headers of the tables name them.
const OWN_ROWS_SAID: [&str; 4] = [
    "Where Polars refuses a dtype of an entry on the three rows, the entry is measured on rows of",
    "its own: `str.json_decode` on the JSON `null`, `interpolate` on a column with no null,",
    "`item` on the first value of the column, which is one value on each table, the empty one too,",
    "`list.item` on lists of one value, and `interpolate_by` by a key with no null.",
];

fn file(header: &str, mut lines: Vec<String>) -> String {
    lines.sort();
    lines.dedup();
    format!("{header}\n{}\n", lines.join("\n"))
}

/// The three files, by name.
pub(super) fn files(generated: &Generated, release: &Release) -> [(&'static str, String); 4] {
    let text =
        |lines: &[&str]| -> Vec<String> { lines.iter().map(|line| (*line).to_owned()).collect() };
    let dtypes = header(
        "Allowed combinations by dtype",
        release,
        &Counts::of(generated.dtypes.iter().map(|line| &line.outcome)),
        &text(&[
            "Each line is: entry | parameter | receiver | argument | outcome.",
            "",
            "An expression method is run in `select` on a column `a` of the receiver dtype. With",
            "`-` for the parameter and the argument, every parameter is at its default. Otherwise",
            "the parameter is given a column `b` of the argument dtype, or, where Polars takes one",
            "value only (`shift`'s `n` and `fill_value`), the number 1 of that dtype, and the others are at",
            "their defaults. `over` is given `partition_by` unless that or `order_by` is the",
            "parameter, each of which it takes alone, and `*more_exprs` extends `partition_by`. A",
            "cast is given the dtype of its receiver and a reinterpretation `signed=true`. A",
            "replacement is given what it replaces and",
            "what replaces it, a column `a` of the receiver's dtype for the one that is not tested,",
            "and a strict one a default, `a` where `old` is tested and `b` otherwise, so that a value",
            "it does not list is not refused; an interval is given `a` for the bound that is not",
            "tested. The columns hold three rows: a value, a null and a value. String is a duration in",
            "days, such as `1d`.",
            "",
        ])
        .into_iter()
        .chain(text(&OWN_ROWS_SAID))
        .collect::<Vec<_>>(),
        RowsSaid::Own,
    );
    let mut contexts_format = text(&[
        "Each line is: entry | context | expression_end | receiver | argument | rules | outcome.",
        "",
        "An entry that is not a step stands in a context: a position of a step that holds an",
        "expression, such as `select`, or such a position inside another expression, such as",
        "`select > over.order_by`. Each entry in each context has two lines, one for each `expression_end`:",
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
        "The rules column names the rules that govern the line, which dageist holds and Polars",
        "does not. The outcome is Polars' alone, whatever the rules say. The rules are:",
    ]);
    // The rules are listed last, so the entries of rows of their own stand before them.
    let at = contexts_format.len() - 2;
    contexts_format.splice(
        at..at,
        text(&OWN_ROWS_SAID).into_iter().chain([String::new()]),
    );
    contexts_format.extend(Rule::ALL.iter().map(|rule| {
        format!(
            "  {}: {}",
            rule.name(),
            dageist_catalog::allowed::rule_statement(*rule)
        )
    }));
    let contexts = header(
        "Allowed entries by context",
        release,
        &Counts::of(generated.contexts.iter().map(|line| &line.outcome)),
        &contexts_format,
        RowsSaid::Own,
    );
    let options = header(
        "Allowed combinations of options",
        release,
        &Counts::of(generated.options.iter().map(|line| &line.outcome)),
        &text(&[
            "Each line is: entry | receiver | options | outcome.",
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
        ])
        .into_iter()
        .chain(text(&OWN_ROWS_SAID))
        .collect::<Vec<_>>(),
        RowsSaid::Own,
    );
    let counts = header(
        "Allowed counts by context",
        release,
        &Counts::of(generated.counts.iter().map(|line| &line.outcome)),
        &text(&[
            "Each line is: context | count | outcome.",
            "",
            "The context table measures each entry as it gives its values. How many values an expression",
            "gives is not an entry's alone, for a method that follows a count keeps it, so this table",
            "measures the counts: an expression that ends in a context and gives one value, as many values",
            "as the table has rows, or another number of them, which the data or the arguments",
            "decide. The columns hold three rows, and the other number is the first two of them.",
            "Where the place needs a `Boolean`, the values are those of a `Boolean` column; in a",
            "join key the other table's key has the dtype the key has; and in a pivot's aggregate",
            "they are the values of a group.",
            "",
            "The outcome is `allowed -`, or `refused <stage>: <Polars' reason>`.",
        ]),
        RowsSaid::Sample,
    );
    [
        (
            "counts.txt",
            file(
                &counts,
                generated
                    .counts
                    .iter()
                    .map(table::CountLine::render)
                    .collect(),
            ),
        ),
        (
            "dtypes.txt",
            file(
                &dtypes,
                generated
                    .dtypes
                    .iter()
                    .map(table::DtypeLine::render)
                    .collect(),
            ),
        ),
        (
            "contexts.txt",
            file(
                &contexts,
                generated
                    .contexts
                    .iter()
                    .map(table::ContextLine::render)
                    .collect(),
            ),
        ),
        (
            "options.txt",
            file(
                &options,
                generated
                    .options
                    .iter()
                    .map(table::OptionLine::render)
                    .collect(),
            ),
        ),
    ]
}

/// The lines that differ, for a failure message.
fn difference(committed: &str, made: &str) -> String {
    let committed_lines: std::collections::BTreeSet<&str> = committed.lines().collect();
    let made_lines: std::collections::BTreeSet<&str> = made.lines().collect();
    let only = |left: &std::collections::BTreeSet<&str>,
                right: &std::collections::BTreeSet<&str>| {
        left.difference(right)
            .take(8)
            .map(|line| format!("    {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!(
        "committed only:\n{}\nPolars now:\n{}",
        only(&committed_lines, &made_lines),
        only(&made_lines, &committed_lines)
    )
}

/// Set in the process that measures, to the directory it writes the tables to.
const OUT: &str = "DAGEIST_TABLES_OUT";

/// Makes the tables in a process of its own that runs Polars on one thread.
///
/// Polars runs the two sides of some operations in parallel and reports the
/// failure that comes first, so a comparison of a `Struct` with another dtype
/// gives one of two reasons from run to run. On one thread it gives the same
/// every time. The pool of threads is fixed when Polars first uses it, which
/// the tests of other modules may have done in this process already, so the
/// measuring is done in a new one.
fn made_by_one_thread() -> [(&'static str, String); 4] {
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
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name))
            .unwrap_or_else(|error| panic!("measuring wrote no {name}: {error}"))
    };
    let made = [
        ("counts.txt", read("counts.txt")),
        ("dtypes.txt", read("dtypes.txt")),
        ("contexts.txt", read("contexts.txt")),
        ("options.txt", read("options.txt")),
    ];
    std::fs::remove_dir_all(&dir).expect("the directory of the tables is removed");
    made
}

/// Measures the tables and writes them to the directory `OUT` names. It does
/// nothing without it: the test above runs it in a process of its own.
#[test]
fn measure_for_the_tables() {
    let Some(dir) = std::env::var_os(OUT) else {
        return;
    };
    let generated = generate();
    for (name, text) in files(&generated, &release()) {
        std::fs::write(PathBuf::from(&dir).join(name), text).expect("a table is written");
    }
}

#[test]
fn the_committed_tables_are_what_polars_gives() {
    let started = Instant::now();
    let files = made_by_one_thread();
    eprintln!("the tables took {:.1?} to make", started.elapsed());
    let committed = [
        table::COUNTS,
        table::DTYPES,
        table::CONTEXTS,
        table::OPTIONS,
    ];
    if std::env::var_os(REFRESH).is_some() {
        // A debug build checks what a release build does not, so it measures another Polars.
        if cfg!(debug_assertions) {
            panic!(
                "the tables are measured as Polars' release runs, in a build without debug \
                 assertions: {REFRESH_COMMAND}"
            );
        }
        for (name, text) in &files {
            let path = root().join("api/catalogue").join(name);
            std::fs::create_dir_all(path.parent().expect("a directory")).expect("a directory");
            std::fs::write(&path, text).expect("the table is written");
        }
        return;
    }
    for ((name, made), committed) in files.iter().zip(committed) {
        assert!(
            committed == made,
            "api/catalogue/{name} is not what Polars gives for the catalogue now. Refresh it with: \
             {REFRESH_COMMAND}\n{}",
            difference(committed, made)
        );
    }
}
