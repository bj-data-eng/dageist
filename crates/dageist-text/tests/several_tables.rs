//! A step that puts several tables together in the text form, `pl.concat([lf, other])`, as Python
//! writes it: the steps before it are the first item of the list, written from a document and read
//! back as the same one, and every other form refused.
//!
//! The documents are written out as the engine reads them, by hand, not made by the reader; the
//! expected strings are written by hand from the form the crate documents.

use dageist_editor::document::Document;
use dageist_engine_contract::{Location, Segment, StepId, TimeZonePolicy};
use dageist_text::{Problem, ReadError, WriteProblem, read, write};

/// A step of `entry` given `arguments`, as a document's JSON holds it.
fn step(id: &str, entry: &str, arguments: &str) -> String {
    format!(r#"{{"id":"{id}","call":{{"entry":"{entry}","arguments":{{{arguments}}}}}}}"#)
}

/// A step of `concat` of the tables `items`, with the arguments `rest` after them.
fn concat(id: &str, items: &[&str], rest: &str) -> String {
    let tables: Vec<String> = items
        .iter()
        .map(|name| format!(r#"{{"table":"{name}"}}"#))
        .collect();
    let arguments = format!(r#""items":{{"list":[{}]}}{rest}"#, tables.join(","));
    step(id, "polars.concat", &arguments)
}

fn head(id: &str) -> String {
    step(id, "LazyFrame.head", r#""n":{"integer":5}"#)
}

fn document(steps: &[String]) -> Document {
    Document::read(
        &format!(r#"{{"version":1,"steps":[{}]}}"#, steps.join(",")),
        TimeZonePolicy::Validate,
    )
    .expect("a document")
}

fn read_back(text: &str) -> Document {
    read(text, TimeZonePolicy::Validate).expect("read")
}

/// Checks that `held` is written as `text` and read back from it as the same document.
fn written_as(held: &Document, text: &str) {
    assert_eq!(write(held).expect("written"), text);
    assert_eq!(read_back(text), *held);
}

fn refused(text: &str) -> ReadError {
    read(text, TimeZonePolicy::Validate).expect_err("refused")
}

#[test]
fn a_concat_stands_around_the_steps_before_it() {
    written_as(
        &document(&[concat("concat", &["other"], "")]),
        "pl.concat([lf, other])\n",
    );
    written_as(&document(&[concat("concat", &[], "")]), "pl.concat([lf])\n");
    written_as(
        &document(&[
            head("head"),
            concat(
                "concat",
                &["other", "third"],
                r#","how":{"choice":"diagonal"}"#,
            ),
            head("head_2"),
        ]),
        "(\n    pl.concat([lf.head(5), other, third], how=\"diagonal\")\n    .head(5)\n)\n",
    );
    written_as(
        &document(&[
            concat("concat", &["other"], ""),
            concat("concat_2", &["third"], r#","rechunk":{"boolean":true}"#),
        ]),
        "pl.concat([pl.concat([lf, other]), third], rechunk=True)\n",
    );
}

#[test]
fn a_name_of_a_concat_stands_before_pl() {
    written_as(
        &document(&[concat("both", &["other"], "")]),
        "# step: both\npl.concat([lf, other])\n",
    );
    written_as(
        &document(&[head("head"), concat("both", &["other"], ""), head("last")]),
        "(\n    # step: both\n    pl.concat([lf.head(5), other])\n    # step: last\n    .head(5)\n)\n",
    );
    // A named concat inside another: its comment stands before its own `pl`.
    written_as(
        &document(&[
            concat("inner", &["other"], ""),
            concat("outer", &["third"], ""),
        ]),
        "# step: outer\npl.concat(\n    [\n        # step: inner\n        pl.concat([lf, other]),\n        third,\n    ],\n)\n",
    );
    // A named step inside the first table.
    written_as(
        &document(&[head("first_rows"), concat("concat", &["other"], "")]),
        "pl.concat(\n    [\n        lf\n        # step: first_rows\n        .head(5),\n        other,\n    ],\n)\n",
    );
}

#[test]
fn every_other_form_of_a_concat_is_refused() {
    // Python has no `lf.concat`.
    for text in ["lf.concat([other])", "lf.head(5).concat([other])"] {
        assert!(
            matches!(refused(text).problem(), Problem::UnknownName(name) if name == "lf.concat"),
            "{text}"
        );
    }
    for text in [
        "pl.concat([other, lf])",
        "pl.concat([])",
        "pl.concat(other)",
        "pl.concat()",
        "pl.concat([pl.col(\"a\")])",
    ] {
        assert!(
            matches!(refused(text).problem(), Problem::NotTheFirstTable),
            "{text}: {:?}",
            refused(text).problem()
        );
    }
    // The table of the step stands once.
    assert!(matches!(
        refused("pl.concat([lf, lf])").problem(),
        Problem::ReservedName(name) if name == "lf"
    ));
    // A function that is not of tables is no start of the steps.
    for text in ["pl.col(\"a\").sort()", "pl.head([lf])"] {
        assert!(
            matches!(refused(text).problem(), Problem::NotOnTheFrame),
            "{text}"
        );
    }
    assert!(matches!(
        refused("# step: a\n# step: b\npl.concat([lf])").problem(),
        Problem::TwoStepNames
    ));
    // A comment names a concat only before its `pl`.
    for text in [
        "(\n    pl\n    # step: both\n    .concat([lf])\n)",
        "# step: a\nlf.head(5)",
        "pl.concat(\n    [lf],\n    # step: a\n)",
    ] {
        assert!(
            matches!(refused(text).problem(), Problem::MisplacedStepName),
            "{text}"
        );
    }
}

#[test]
fn a_union_is_written_as_a_concat_is() {
    let union = step(
        "union",
        "polars.union",
        r#""items":{"list":[{"table":"other"}]},"how":{"choice":"align"}"#,
    );
    written_as(
        &document(&[head("head"), union]),
        "pl.union([lf.head(5), other], how=\"align\")\n",
    );
    assert!(matches!(
        refused("lf.union([other])").problem(),
        Problem::UnknownName(name) if name == "lf.union"
    ));
}

#[test]
fn a_refusal_of_an_item_names_its_text() {
    // The second item of the list is the first of `items`.
    let text = "pl.concat([lf, 1])";
    let error = read(text, TimeZonePolicy::Validate).expect_err("refused");
    let span = error.span();
    assert_eq!(&text[span.start().offset()..span.end().offset()], "1");
}

#[test]
fn a_concat_or_union_given_no_items_is_not_written() {
    // A list is how the text form holds the table of the step, so that no text leaves `items` out.
    for entry in ["polars.concat", "polars.union"] {
        let held = document(&[head("head"), step("together", entry, "")]);
        let error = write(&held).expect_err("not written");
        assert_eq!(error.problem(), &WriteProblem::NoItems, "{entry}");
        let items = Location::of_step(1, Some(StepId::new("together").expect("an id")))
            .then(Segment::Parameter("items".to_owned()));
        assert_eq!(error.location(), &items, "{entry}");
    }
}
