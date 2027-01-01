//! The claim that the inner dtype of a list or an array does not change what an ordinary
//! method accepts, held by a run of Polars.
//!
//! The tables hold lines for the list of integers, the list of strings and the array of integers,
//! and read any other list or array as the one that stands for it ([`Representative::sibling`]).
//! That is true of a method only where Polars judges the two alike, so this runs every combination
//! of every class that is read so, in a process of its own on one thread as the tables are made,
//! and finds the methods for which Polars judges one differently from the line that is read for it:
//! it refuses where the line allows, allows where it refuses, refuses at another stage, or gives
//! another class or another number of values. Those are the methods that [`SENSITIVE`] names, and
//! no others, and the tables measure them on more classes.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

use dageist_catalog::allowed::Representative;
use dageist_catalog::allowed::table::{
    Looked, Outcome, Produces, SENSITIVE, Tables, is_read_apart_from_structs, measured_classes,
    restored,
};

use super::generate::{
    DtypeIndex, dtype_jobs_over, dtype_line, in_parallel, option_candidate, option_line,
    option_parameters, option_sets,
};
use dageist_catalog::allowed::table::DtypeLine;
use dageist_catalog::{Applies, Kind};

/// Set in the process that measures, to the file it writes what differs to.
const OUT: &str = "DAGEIST_SIBLINGS_OUT";

fn polars_result(produces: Option<&Produces>) -> String {
    produces.map_or_else(
        || "-".to_owned(),
        |produces| format!("{} {}", produces.result, produces.result_length.name()),
    )
}

/// What differs between Polars and the line read for the class that stands for each, or `None`.
fn difference(polars: &Outcome, table: &Outcome) -> Option<String> {
    match (polars, table) {
        (Outcome::Allowed(polars), Outcome::Allowed(table)) => {
            let class = |produces: &Option<Produces>| {
                produces
                    .as_ref()
                    .map(|produces| (produces.result.class(), produces.result_length))
            };
            (class(polars) != class(table)).then(|| {
                format!(
                    "Polars gives {}, the table {}",
                    polars_result(polars.as_ref()),
                    polars_result(table.as_ref())
                )
            })
        }
        (Outcome::Refused(polars), Outcome::Refused(table)) => {
            (polars.stage != table.stage).then(|| {
                format!(
                    "Polars refuses at {:?}, the table at {:?}",
                    polars.stage, table.stage
                )
            })
        }
        (Outcome::Allowed(_), Outcome::Refused(table)) => Some(format!(
            "Polars allows it, the table refuses it: {}",
            table.text
        )),
        (Outcome::Refused(polars), Outcome::Allowed(_)) => Some(format!(
            "Polars refuses it, the table allows it: {}",
            polars.text
        )),
    }
}

/// Measures every combination read as its sibling and writes the entries for which Polars judges
/// one differently to the file `OUT` names, one line for each, with one example. It does nothing
/// without it: the test below runs it in a process of its own.
#[test]
fn measure_the_siblings() {
    let Some(path) = std::env::var_os(OUT) else {
        return;
    };
    let tables = Tables::committed();
    let jobs: Vec<_> = dtype_jobs_over(|_| Representative::ALL.to_vec())
        .into_iter()
        .filter(|job| {
            // A method that is named is measured on more classes than the others: what it needs
            // them for is what the classes it is measured on without them leave to differ.
            let id = job.entry.id().as_str();
            let measured = if SENSITIVE.contains(&id) {
                &Representative::MEASURED[..]
            } else {
                measured_classes(id)
            };
            [job.receiver, job.argument]
                .into_iter()
                .flatten()
                .any(|class| !measured.contains(&class))
        })
        .collect();
    let found = in_parallel(&jobs, |job| {
        let line = dtype_line(job);
        // What a panic of Polars' says is no judgment of the element, and what refuses it is a
        // rule.
        let panicked = matches!(
            &line.outcome,
            Outcome::Refused(reason) if reason.text.starts_with("Polars panicked")
        );
        // A list or an array of structs that the method is measured on is read as itself.
        let sibling = |class: Option<Representative>| {
            class.map(|class| {
                let measured = measured_classes(job.entry.id().as_str());
                if class.is_of_structs() && measured.contains(&class) {
                    class
                } else {
                    class.sibling()
                }
            })
        };
        // The walk judges none of these.
        if let (Some(receiver), Some(argument)) = (line.receiver, line.argument)
            && is_read_apart_from_structs(line.entry, receiver, argument)
        {
            return None;
        }
        let table = match tables.dtype(
            line.entry,
            line.parameter,
            sibling(line.receiver),
            sibling(line.argument),
        ) {
            Looked::Line(outcome) => restored(
                &outcome,
                &[line.receiver, line.argument],
                &[sibling(line.receiver), sibling(line.argument)],
            ),
            Looked::NotJudged | Looked::Missing => return None,
        };
        difference(&line.outcome, &table).map(|said| {
            (
                job.entry.id().as_str(),
                format!(
                    "{}{}: on {}, given {}: {said}",
                    if panicked { "PANIC " } else { "" },
                    job.parameter.unwrap_or("-"),
                    line.receiver
                        .map_or_else(|| "-".to_owned(), |class| class.to_string()),
                    line.argument
                        .map_or_else(|| "-".to_owned(), |class| class.to_string()),
                ),
            )
        })
    });
    // The option table too: what a method gives with its options set, on the lists and arrays
    // that it is not measured on, is judged by the line of the class that stands for them.
    let dtype_lines: Vec<DtypeLine> = tables
        .dtypes
        .iter()
        .map(
            |((entry, parameter, receiver, argument), outcome)| DtypeLine {
                entry,
                parameter,
                receiver,
                argument,
                outcome: outcome.clone(),
            },
        )
        .collect();
    let index = DtypeIndex::new(&dtype_lines);
    let mut option_jobs = Vec::new();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == Applies::Expression)
    {
        let id = entry.id().as_str();
        let parameters = option_parameters(entry);
        if parameters.is_empty() {
            continue;
        }
        let sets = option_sets(&parameters);
        for class in Representative::ALL
            .into_iter()
            .filter(|class| class.is_nested() && !measured_classes(id).contains(class))
        {
            let candidate = option_candidate(entry, class, &index);
            for set in &sets {
                option_jobs.push((entry, set.clone(), candidate.clone(), class));
            }
        }
    }
    let by_options = in_parallel(&option_jobs, |(entry, set, candidate, class)| {
        let line = option_line(entry, set, Some(candidate));
        let sibling = class.sibling();
        let table = tables
            .options
            .get(&(line.entry, Some(sibling), line.options.clone()))?;
        // What a call given the dtype it gives gives is that dtype, whatever it follows.
        let by_a_word = line.options.iter().any(|(name, _)| {
            entry
                .parameters()
                .iter()
                .any(|parameter| parameter.name() == *name && parameter.kind() == Kind::Dtype)
        });
        let table = if by_a_word {
            table.clone()
        } else {
            restored(table, &[Some(*class)], &[Some(sibling)])
        };
        difference(&line.outcome, &table).map(|said| {
            (
                entry.id().as_str(),
                format!("options {:?} on {class}: {said}", line.options),
            )
        })
    });
    let mut text = String::new();
    let mut entries = BTreeSet::new();
    for (entry, said) in found
        .into_iter()
        .flatten()
        .chain(by_options.into_iter().flatten())
    {
        if entries.insert(entry) {
            text.push_str(&format!("{entry} | {said}\n"));
        }
    }
    std::fs::write(PathBuf::from(path), text).expect("what differs is written");
}

#[test]
fn only_the_methods_that_depend_on_the_inner_dtype_judge_a_list_or_an_array_unlike_its_sibling() {
    let file = std::env::temp_dir().join(format!("dageist-siblings-{}", std::process::id()));
    let status = Command::new(std::env::current_exe().expect("the test program"))
        .args([
            "--exact",
            "allowed::tests::siblings::measure_the_siblings",
            "--test-threads=1",
        ])
        .env(OUT, &file)
        .env("POLARS_MAX_THREADS", "1")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("the test program runs");
    assert!(status.success(), "measuring the siblings failed");
    let differing = std::fs::read_to_string(&file).expect("the siblings were measured");
    std::fs::remove_file(&file).expect("the file is removed");
    let found: BTreeSet<&str> = differing
        .lines()
        .filter_map(|line| line.split_once(" | ").map(|(entry, _)| entry))
        .collect();
    let named: BTreeSet<&str> = SENSITIVE.into_iter().collect();
    let unnamed: Vec<&str> = found.difference(&named).copied().collect();
    let unproved: Vec<&str> = named.difference(&found).copied().collect();
    assert!(
        unnamed.is_empty() && unproved.is_empty(),
        "Polars judges a list or an array unlike the class that stands for it for the methods \
         {unnamed:?}, which the tables must measure on more of them, and the methods {unproved:?} \
         are named though it does not:\n{differing}"
    );
}

#[test]
fn a_method_that_does_not_depend_on_the_inner_dtype_is_judged_for_every_list_and_array() {
    let tables = Tables::committed();
    for entry in dageist_catalog::entries()
        .iter()
        .filter(|entry| entry.applies() == dageist_catalog::Applies::Expression)
        .filter(|entry| !SENSITIVE.contains(&entry.id().as_str()))
    {
        let id = entry.id().as_str();
        for job in dtype_jobs_over(|_| Representative::ALL.to_vec())
            .into_iter()
            .filter(|job| job.entry.id().as_str() == id)
        {
            let looked = tables.dtype(id, job.parameter, job.receiver, job.argument);
            assert!(
                matches!(looked, Looked::Line(_)),
                "{id} {:?} on {:?} given {:?} is {looked:?}",
                job.parameter,
                job.receiver,
                job.argument
            );
        }
    }
}

#[test]
fn a_method_that_depends_on_the_inner_dtype_is_judged_for_the_classes_it_is_measured_on() {
    let tables = Tables::committed();
    for id in SENSITIVE {
        let measured = measured_classes(id);
        // The classes of the tables' own, and a list and an array of each class that such a
        // method is measured on as well.
        assert_eq!(measured.len(), 46, "{id}");
        for job in dtype_jobs_over(|_| Representative::ALL.to_vec())
            .into_iter()
            .filter(|job| job.entry.id().as_str() == id)
        {
            let all_measured = [job.receiver, job.argument]
                .into_iter()
                .flatten()
                .all(|class| measured.contains(&class));
            let looked = tables.dtype(id, job.parameter, job.receiver, job.argument);
            assert_eq!(
                matches!(looked, Looked::Line(_)),
                all_measured,
                "{id} {:?} on {:?} given {:?} is {looked:?}",
                job.parameter,
                job.receiver,
                job.argument
            );
        }
    }
}
