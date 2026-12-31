//! Documents written in the text form and read back, with each type of refusal and its span and
//! reason.
//!
//! The expected strings are written by hand from the form the crate documents; the expected
//! documents are made by the engine's edits, as the step editor makes them, not by the reader.

use dageist_catalog::Reason;
use dageist_editor::document::{Cause, Document};
use dageist_engine_contract::polars::QuestionContext;
use dageist_engine_contract::{
    DocumentDtype, Location, RequestContext, Root, Segment, StepId, TimeZonePolicy, Value,
};
use dageist_text::{Problem, WriteProblem, read, write};

use dageist_test_support::authored::{self, added};
use dageist_test_support::questions::FixtureQuestions;

fn previous_order() -> Document {
    let request = RequestContext::within(std::time::Duration::from_secs(60));
    let replies = FixtureQuestions {
        basic_literals: true,
        ..FixtureQuestions::default()
    };
    authored::previous_order(QuestionContext::new(&replies, &request))
}

const PREVIOUS_ORDER: &str = "lf.with_columns(
    previous_order=pl.col(\"ordered_at\").shift(1).over(pl.col(\"customer_id\")),
)
";

#[test]
fn a_document_the_editor_made_writes_as_the_polars_calls_it_is() {
    assert_eq!(write(&previous_order()).expect("written"), PREVIOUS_ORDER);
}

#[test]
fn the_polars_calls_read_as_the_document_the_editor_made() {
    assert_eq!(
        read(PREVIOUS_ORDER, TimeZonePolicy::Validate).expect("read"),
        previous_order()
    );
    let written_otherwise = "(lf.with_columns(\n  previous_order = pl.col('ordered_at')\n    .shift(n=1)\n    .over([pl.col(\"customer_id\")]),\n))";
    assert_eq!(
        read(written_otherwise, TimeZonePolicy::Validate).expect("read"),
        previous_order()
    );
}

#[test]
fn a_step_named_as_the_editor_names_it_is_written_without_its_name() {
    let document = added(
        &added(&previous_order(), 1, "LazyFrame.sort"),
        2,
        "LazyFrame.sort",
    );
    let names: Vec<&str> = document
        .steps()
        .iter()
        .map(|step| step.id().as_str())
        .collect();
    assert_eq!(names, ["with_columns", "sort", "sort_2"]);
    let text = write(&document).expect("written");
    assert!(!text.contains("# step:"), "{text}");
    assert_eq!(
        read(&text, TimeZonePolicy::Validate).expect("read"),
        document
    );
}

#[test]
fn a_step_named_otherwise_keeps_its_name_through_a_comment() {
    // The second sort is added first, so it holds the name `sort` and stands after `sort_2`.
    let document = added(
        &added(&previous_order(), 1, "LazyFrame.sort"),
        1,
        "LazyFrame.sort",
    );
    let names: Vec<&str> = document
        .steps()
        .iter()
        .map(|step| step.id().as_str())
        .collect();
    assert_eq!(names, ["with_columns", "sort_2", "sort"]);
    let text = write(&document).expect("written");
    assert_eq!(
        text,
        "(\n    lf\n    .with_columns(\n        previous_order=pl.col(\"ordered_at\").shift(1).over(pl.col(\"customer_id\")),\n    )\n    # step: sort_2\n    .sort(...)\n    # step: sort\n    .sort(...)\n)\n"
    );
    assert_eq!(
        read(&text, TimeZonePolicy::Validate).expect("read"),
        document
    );
}

#[test]
fn a_name_that_is_no_bare_word_is_written_as_a_string() {
    let named = "(\n    lf\n    # step: \"latest order\"\n    .sort(pl.col(\"ordered_at\"))\n)\n";
    let document = read(named, TimeZonePolicy::Validate).expect("read");
    assert_eq!(document.steps()[0].id().as_str(), "latest order");
    assert_eq!(write(&document).expect("written"), named);
}

#[test]
fn an_input_named_by_no_free_python_identifier_is_not_written() {
    let document = read("lf.filter(limit)", TimeZonePolicy::Validate).expect("read");
    assert!(matches!(
        document.steps()[0].call().argument("predicates"),
        Some(Value::List(items)) if matches!(&items[..], [Value::Expression(expression)] if expression.root() == &Root::Input("limit".to_owned()))
    ));
    for name in ["pl", "lf", "dg", "None", "class", "two words"] {
        let document = Document::new(vec![
            read("lf.filter(...)", TimeZonePolicy::Validate)
                .expect("read")
                .steps()[0]
                .clone(),
        ])
        .expect("a document")
        .set_root(
            &Location::of_step(0, Some(StepId::new("filter").expect("a name")))
                .then(Segment::Parameter("predicates".to_owned()))
                .then(Segment::Item(0)),
            Root::Input(name.to_owned()),
        )
        .expect("the input is set");
        let error = write(&document).expect_err("not written");
        assert_eq!(error.problem(), &WriteProblem::Name(name.to_owned()));
    }
}

/// Reads `text`, which is refused, and checks the refusal's span, as the line and the columns it
/// starts and ends at, its problem, and words of its reason.
fn refused(text: &str, at: (usize, usize, usize), problem: fn(&Problem) -> bool, words: &str) {
    let error = read(text, TimeZonePolicy::Validate).expect_err("the text is refused");
    let span = error.span();
    assert_eq!(
        (
            span.start().line(),
            span.start().column(),
            span.end().column()
        ),
        at,
        "{text}: {error}"
    );
    assert_eq!(span.start().line(), span.end().line(), "{error}");
    assert!(problem(error.problem()), "{text}: {:?}", error.problem());
    let reason = error.to_string();
    assert!(reason.contains(words), "{text}: {reason}");
}

#[test]
fn a_name_the_catalogue_lacks_is_refused_at_the_name() {
    refused(
        "lf.sorted(pl.col(\"a\"))",
        (1, 4, 10),
        |problem| matches!(problem, Problem::UnknownName(name) if name == "lf.sorted"),
        "the catalogue has no `lf.sorted`",
    );
    refused(
        "lf.filter(pl.col(\"a\").str.lenght())",
        (1, 23, 33),
        |problem| matches!(problem, Problem::UnknownName(name) if name == ".str.lenght"),
        "no `.str.lenght`",
    );
}

#[test]
fn a_form_the_catalogue_leaves_out_is_refused_with_its_recorded_reason() {
    refused(
        "lf.with_columns(pl.col(\"a\").map_elements(1))",
        (1, 29, 41),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.map_elements",
                    reason: Reason::TakesPythonFunction
                }
            )
        },
        "it takes a Python function",
    );
    refused(
        "lf.with_columns(pl.col(\"a\").cut([1]))",
        (1, 29, 32),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.cut",
                    reason: Reason::Deprecated
                }
            )
        },
        "Polars deprecates it",
    );
    refused(
        "lf.with_columns(pl.col(\"a\").__add__(1))",
        (1, 29, 36),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.__add__",
                    reason: Reason::NeverOffered
                }
            )
        },
        "Python's syntax for one",
    );
}

#[test]
fn a_reader_of_an_expression_or_a_query_is_refused_as_no_operation_a_step_uses() {
    refused(
        "lf.with_columns(pl.col(\"a\").meta.is_column())",
        (1, 29, 43),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.meta.is_column",
                    reason: Reason::NeverOffered
                }
            )
        },
        "it is no operation a step uses",
    );
    refused(
        "lf.with_columns(pl.col(\"a\").inspect())",
        (1, 29, 36),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.inspect",
                    reason: Reason::NeverOffered
                }
            )
        },
        "it is no operation a step uses",
    );
    refused(
        "lf.describe()",
        (1, 4, 12),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "LazyFrame.describe",
                    reason: Reason::NeverOffered
                }
            )
        },
        "it is no operation a step uses",
    );
}

#[test]
fn a_call_that_cannot_be_where_it_is_is_refused_with_the_catalogues_reason() {
    refused(
        "lf.col(\"a\")",
        (1, 4, 7),
        |problem| matches!(problem, Problem::Refused(refusal) if matches!(refusal.cause(), Cause::WrongPosition { entry: "polars.col", .. })),
        "polars.col",
    );
    refused(
        "lf.filter(pl.col(\"a\").col(\"b\"))",
        (1, 23, 26),
        |problem| matches!(problem, Problem::Refused(refusal) if matches!(refusal.cause(), Cause::WrongPosition { entry: "polars.col", .. })),
        "polars.col",
    );
    refused(
        "lf.filter(pl.when(pl.col(\"a\")).otherwise(1))",
        (1, 32, 41),
        |problem| matches!(problem, Problem::Refused(refusal) if matches!(refusal.cause(), Cause::OutOfOrder { .. })),
        "then",
    );
}

#[test]
fn an_argument_the_catalogue_refuses_is_refused_at_the_argument() {
    refused(
        "lf.head(rows=5)",
        (1, 9, 13),
        |problem| matches!(problem, Problem::Refused(_)),
        "Unknown parameter `rows`",
    );
    refused(
        "lf.head(\"five\")",
        (1, 9, 15),
        |problem| matches!(problem, Problem::Refused(_)),
        "`n` takes an integer, not a string",
    );
    refused(
        "lf.with_columns(pl.col(\"a\").rank(method=\"middle\"))",
        (1, 41, 49),
        |problem| matches!(problem, Problem::Refused(_)),
        "`method` has no option \"middle\"",
    );
    refused(
        "lf.sort(pl.col(\"a\"), descending=[True, 2])",
        (1, 40, 41),
        |problem| matches!(problem, Problem::Refused(_)),
        "`descending` takes a Boolean",
    );
    refused(
        "lf.head(1, 2)",
        (1, 12, 13),
        |problem| {
            matches!(
                problem,
                Problem::TooManyArguments {
                    entry: "LazyFrame.head",
                    takes: 1
                }
            )
        },
        "takes 1 argument by position",
    );
    refused(
        "lf.head(99999999999999999999)",
        (1, 9, 29),
        |problem| matches!(problem, Problem::IntegerOutOfRange(_)),
        "`Int64`",
    );
    refused(
        "lf.with_columns(pl.col(\"a\").cast(pl.Decimal))",
        (1, 34, 44),
        |problem| matches!(problem, Problem::Dtype(_)),
        "\"Decimal\" is not a dtype",
    );
    refused(
        "lf.head(*[1])",
        (1, 9, 13),
        |problem| matches!(problem, Problem::Spread),
        "starred parameter",
    );
}

#[test]
fn what_is_no_expression_where_one_goes_is_refused_there() {
    refused(
        "lf.filter(\"a\")",
        (1, 11, 14),
        |problem| matches!(problem, Problem::StringForAnExpression),
        "pl.col(...)",
    );
    refused(
        "lf.filter(pl)",
        (1, 11, 13),
        |problem| matches!(problem, Problem::ReservedName(name) if name == "pl"),
        "cannot name an input",
    );
    refused(
        "lf.filter((1).abs())",
        (1, 11, 14),
        |problem| matches!(problem, Problem::MethodOfALiteral),
        "pl.lit(...)",
    );
    refused(
        "lf.filter([pl.col(\"a\")])",
        (1, 11, 24),
        |problem| {
            matches!(
                problem,
                Problem::Form {
                    expects: "an expression",
                    found: "a list"
                }
            )
        },
        "an expression goes here, not a list",
    );
}

#[test]
fn source_that_is_no_sequence_of_steps_on_lf_is_refused() {
    refused(
        "df.head()",
        (1, 1, 3),
        |problem| matches!(problem, Problem::NotOnTheFrame),
        "start from `lf`",
    );
    refused(
        "lf.head",
        (1, 4, 8),
        |problem| matches!(problem, Problem::NotCalled),
        "called",
    );
    refused(
        "lf.filter(lambda row: row)",
        (1, 11, 17),
        |problem| matches!(problem, Problem::Syntax(dageist_syntax::SyntaxProblem::Keyword(word)) if word == "lambda"),
        "a lambda is not read",
    );
    refused(
        "lf.filter(pl.col(\"a\") > 1)",
        (1, 23, 24),
        |problem| {
            matches!(
                problem,
                Problem::Syntax(dageist_syntax::SyntaxProblem::Operator(_))
            )
        },
        "operator `>`",
    );
}

#[test]
fn a_step_name_where_it_names_no_step_is_refused() {
    refused(
        "lf.filter(\n    # step: here\n    pl.col(\"a\"),\n)",
        (2, 5, 17),
        |problem| matches!(problem, Problem::MisplacedStepName),
        "before a step's dot",
    );
    refused(
        "lf.filter(\n    pl.col(\"a\")\n    # step: here\n    .is_null(),\n)",
        (3, 5, 17),
        |problem| matches!(problem, Problem::MisplacedStepName),
        "before a step's dot",
    );
    refused(
        "(\n    lf\n    # step: one\n    # step: two\n    .head()\n)",
        (4, 5, 16),
        |problem| matches!(problem, Problem::TwoStepNames),
        "named twice",
    );
    refused(
        "(\n    lf\n    # step:\n    .head()\n)",
        (3, 5, 12),
        |problem| matches!(problem, Problem::EmptyStepName),
        "names no step",
    );
    refused(
        "(\n    lf\n    # step: first\n    .head()\n    # step: first\n    .tail()\n)",
        (5, 5, 18),
        |problem| matches!(problem, Problem::Refused(refusal) if matches!(refusal.cause(), Cause::DuplicateStep(_))),
        "first",
    );
}

#[test]
fn a_call_with_no_name_before_it_is_refused_at_its_brackets() {
    refused(
        "lf.sort(pl.col(\"a\"))()",
        (1, 21, 23),
        |problem| matches!(problem, Problem::CallWithoutName),
        "a call names what it calls",
    );
}

#[test]
fn none_where_an_expression_goes_is_refused_and_pl_lit_of_none_is_written_out() {
    refused(
        "lf.with_columns(pl.col(\"a\").fill_null(None))",
        (1, 39, 43),
        |problem| matches!(problem, Problem::NoneForAnExpression),
        "pl.lit(None)",
    );
    let text = "lf.with_columns(pl.col(\"a\").fill_null(pl.lit(None)))\n";
    assert_eq!(
        write(&read(text, TimeZonePolicy::Validate).expect("read")).expect("written"),
        text
    );
}

/// `with_columns` given its pairs, `{key: pl.col("a")}`, before its expressions, `[pl.col("b")]`,
/// as a document's JSON may hold them.
fn pairs_before_expressions(key: &str) -> Document {
    let column = |name: &str| {
        format!(
            r#"{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["{name}"]}}}}}},"methods":[]}}}}"#
        )
    };
    let json = format!(
        r#"{{"version":1,"steps":[{{"id":"with_columns","call":{{"entry":"LazyFrame.with_columns","arguments":{{"named_exprs":{{"pairs":[[{{"columns":["{key}"]}},{a}]]}},"exprs":{{"list":[{b}]}}}}}}}}]}}"#,
        a = column("a"),
        b = column("b"),
    );
    Document::read(&json, TimeZonePolicy::Validate).expect("the document reads")
}

#[test]
fn expressions_after_pairs_by_name_keep_their_position() {
    let document = pairs_before_expressions("total");
    let text = write(&document).expect("written");
    assert_eq!(
        text,
        "lf.with_columns(total=pl.col(\"a\"), *[pl.col(\"b\")])\n"
    );
    assert_eq!(
        read(&text, TimeZonePolicy::Validate).expect("read"),
        document
    );
}

#[test]
fn expressions_after_pairs_written_as_a_dict_are_written_before_them() {
    let document = pairs_before_expressions("grand total");
    let text = write(&document).expect("written");
    assert_eq!(
        text,
        "lf.with_columns(*[pl.col(\"b\")], **{\"grand total\": pl.col(\"a\")})\n"
    );
    let read = read(&text, TimeZonePolicy::Validate).expect("read");
    let order: Vec<&str> = read.steps()[0]
        .call()
        .arguments()
        .iter()
        .map(|given| given.parameter())
        .collect();
    assert_eq!(order, ["exprs", "named_exprs"]);
    assert_eq!(
        read.steps()[0].call().argument("named_exprs"),
        document.steps()[0].call().argument("named_exprs")
    );
    assert_eq!(
        read.steps()[0].call().argument("exprs"),
        document.steps()[0].call().argument("exprs")
    );
}

#[test]
fn a_dtype_in_a_zone_outside_the_database_is_read_under_the_bypass_only() {
    let text = "lf.with_columns(pl.col(\"a\").cast(pl.Datetime(\"us\", \"Not/AZone\")))\n";
    let refusal = read(text, TimeZonePolicy::Validate).expect_err("validation refuses the zone");
    assert!(matches!(refusal.problem(), Problem::Dtype(_)), "{refusal}");
    let kept = read(text, TimeZonePolicy::Bypass).expect("the bypass keeps the zone");
    let written = write(&kept).expect("written");
    assert_eq!(read(&written, TimeZonePolicy::Bypass).expect("read"), kept);
}

#[test]
fn every_dtype_word_of_a_document_is_written_and_read_back() {
    let listed = DocumentDtype::listed();
    let words = listed.iter().map(ToString::to_string).chain(
        [
            "List(Binary)",
            "Enum(categories=[])",
            "Enum(categories=['a', \"it's\", 'b\\\\c'])",
            "List(Enum(categories=['a']))",
        ]
        .map(str::to_owned),
    );
    let mut written = Vec::new();
    for word in words {
        let json = format!(
            r#"{{"version":1,"steps":[{{"id":"with_columns","call":{{"entry":"LazyFrame.with_columns","arguments":{{"named_exprs":{{"pairs":[[{{"columns":["x"]}},{{"expression":{{"root":{{"entry":"polars.col","arguments":{{"name":{{"columns":["a"]}}}}}},"methods":[{{"entry":"Expr.cast","arguments":{{"dtype":{{"dtype":"{word}"}}}}}}]}}}}]]}}}}}}}}]}}"#,
            word = word.replace('\\', "\\\\").replace('"', "\\\""),
        );
        let document = Document::read(&json, TimeZonePolicy::Validate).expect("the document reads");
        let text = write(&document).expect("written");
        assert_eq!(
            read(&text, TimeZonePolicy::Validate).expect("read"),
            document,
            "{word}: {text}"
        );
        written.push(text);
    }
    for dtype in [
        "pl.Binary",
        "pl.List(pl.Binary)",
        "pl.Categorical",
        r#"pl.Enum(categories=["a", "it's", "b\\c"])"#,
        "pl.List(pl.Enum(categories=[\"a\"]))",
    ] {
        let cast = format!(".cast({dtype})");
        assert!(written.iter().any(|text| text.contains(&cast)), "{dtype}");
    }
}

#[test]
fn pairs_whose_names_repeat_are_written_as_a_dict() {
    let json = r#"{"version":1,"steps":[{"id":"with_columns","call":{"entry":"LazyFrame.with_columns","arguments":{"named_exprs":{"pairs":[[{"columns":["x"]},{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["a"]}}},"methods":[]}}],[{"columns":["x"]},{"expression":{"root":{"entry":"polars.col","arguments":{"name":{"columns":["b"]}}},"methods":[]}}]]}}}}]}"#;
    let document = Document::read(json, TimeZonePolicy::Validate).expect("the document reads");
    let text = write(&document).expect("written");
    assert_eq!(
        text,
        "lf.with_columns(**{\"x\": pl.col(\"a\"), \"x\": pl.col(\"b\")})\n"
    );
    assert_eq!(
        read(&text, TimeZonePolicy::Validate).expect("read"),
        document
    );
}

#[test]
fn a_list_literal_is_written_as_the_list_python_takes_and_read_back_as_the_same_document() {
    for text in [
        "lf.with_columns(pl.col(\"a\").is_in(pl.lit([1, 2, 3])))\n",
        "lf.with_columns(pl.col(\"a\").is_in(pl.lit([\"x\", \"y\", None])))\n",
        "lf.with_columns(pl.col(\"a\").is_in(pl.lit([1.5, 2, True])))\n",
        "lf.with_columns(pl.col(\"a\").is_in(pl.lit([])))\n",
        "lf.with_columns(pl.col(\"a\").is_in(pl.lit([1, 2], dtype=pl.List(pl.Int8))))\n",
        "lf.with_columns(\n    pl.col(\"a\")\n    .dt.add_business_days(\n        1,\n        week_mask=[True, True, True, True, True, False, False],\n        holidays=pl.lit([\"2024-03-04\"], dtype=pl.List(pl.Date)),\n        roll=\"forward\",\n    ),\n)\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text);
        assert_eq!(
            read(
                &write(&document).expect("written"),
                TimeZonePolicy::Validate
            )
            .expect("read"),
            document
        );
    }
}

#[test]
fn the_bin_methods_and_str_decode_are_written_as_python_takes_them_and_read_back() {
    for call in [
        "bin.contains(pl.lit(\"x\"))",
        "bin.starts_with(pl.col(\"b\"))",
        "bin.ends_with(pl.lit(\"x\"))",
        "bin.find(pl.col(\"b\"))",
        "bin.find_many(pl.lit([\"x\"]), ascii_case_insensitive=True, overlapping=True)",
        "bin.decode(\"hex\", strict=False)",
        "bin.encode(\"base64\")",
        "bin.size()",
        "bin.size(\"kb\")",
        "bin.reinterpret(dtype=pl.Datetime(\"ms\"), endianness=\"big\")",
        "bin.slice(1, length=2)",
        "bin.head()",
        "bin.tail(-1)",
        "bin.get(0, null_on_oob=True)",
        "str.decode(\"base64\")",
    ] {
        let text = format!("lf.with_columns(pl.col(\"a\").{call})\n");
        let document = read(&text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        let written = write(&document).expect("written");
        assert_eq!(
            read(&written, TimeZonePolicy::Validate).expect("read"),
            document,
            "{written}"
        );
    }
}

/// Each call of the `cat` namespace and of the binning methods is written as it is read: a count
/// or a list of breakpoints or fractions, `labels` as a list or `False`, and each dtype word of a
/// `Categorical` and an `Enum`.
#[test]
fn the_cat_methods_and_the_binning_methods_are_written_as_python_takes_them_and_read_back() {
    for call in [
        "cat.len_bytes()",
        "cat.len_chars()",
        "cat.starts_with(\"a\")",
        "cat.ends_with(\"a\")",
        "cat.slice(-2)",
        "cat.slice(1, length=2)",
        "cat.physical()",
        "cat.to(pl.Categorical)",
        "cat.to(pl.Enum(categories=[\"x\", \"y\"]), strict=False)",
        "bin_intervals([1, 2.5], labels=False)",
        "bin_intervals([\"a\"], labels=[\"low\", \"high\"], include_intervals=True, right_closed=True)",
        "bin_intervals([None], labels=False)",
        "bin_intervals([], labels=[\"a\"])",
        "bin_intervals(3, labels=False)",
        "bin_quantiles(0.5, labels=False)",
        "bin_quantiles([0.25, 0.75], labels=False, right_closed=True)",
        "bin_ranks(4, labels=False, include_intervals=True)",
    ] {
        let text = format!("lf.select(pl.col(\"a\").{call})\n");
        let document = read(&text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        let written = write(&document).expect("written");
        assert_eq!(
            read(&written, TimeZonePolicy::Validate).expect("read"),
            document,
            "{written}"
        );
    }
}

#[test]
fn what_lit_cannot_hold_is_refused_with_the_dtypes_it_takes_a_list_of_them_among_them() {
    let error = read(
        "lf.with_columns(pl.lit(pl.col(\"a\")))",
        TimeZonePolicy::Validate,
    )
    .expect_err("the text is refused");
    let reason = error.to_string();
    assert!(
        reason.contains("an integer, a float, a string, a Boolean or a list literal"),
        "{reason}"
    );
}

#[test]
fn the_methods_that_take_another_list_are_written_as_python_takes_them_and_read_back() {
    for text in [
        "lf.with_columns(pl.col(\"a\").list.set_union(pl.col(\"b\")))\n",
        "lf.with_columns(pl.col(\"a\").list.set_difference(pl.lit([1, 2])))\n",
        "lf.with_columns(pl.col(\"a\").list.set_intersection(pl.col(\"b\")))\n",
        "lf.with_columns(pl.col(\"a\").list.set_symmetric_difference(pl.col(\"b\")))\n",
        "lf.with_columns(pl.col(\"a\").list.concat([pl.col(\"b\"), pl.col(\"c\")]))\n",
        "lf.with_columns(pl.col(\"a\").list.concat(pl.lit([1, 2])))\n",
        "lf.with_columns(pl.col(\"a\").list.gather(pl.col(\"i\")))\n",
        "lf.with_columns(pl.col(\"a\").list.gather(pl.lit([0, 2]), null_on_oob=True))\n",
        "lf.with_columns(pl.col(\"a\").arr.dot(pl.col(\"b\")))\n",
        "lf.with_columns(pl.col(\"a\").arr.dot(pl.lit([1, 2]).list.to_array(2)))\n",
        "lf.with_columns(\n    pl.col(\"a\").str.contains_any(pl.lit([\"x\", \"y\"]), ascii_case_insensitive=True),\n)\n",
        "lf.with_columns(pl.col(\"a\").str.extract_many(pl.lit([\"x\", \"y\"]), overlapping=True))\n",
        "lf.with_columns(pl.col(\"a\").str.find_many(pl.col(\"b\"), leftmost=True))\n",
        "lf.with_columns(pl.col(\"a\").bin.find_many(pl.col(\"b\"), leftmost=True))\n",
        "lf.with_columns(pl.col(\"a\").str.replace_many(pl.lit([\"x\", \"y\"]), pl.lit([\"1\", \"2\"])))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text);
        assert_eq!(
            read(
                &write(&document).expect("written"),
                TimeZonePolicy::Validate
            )
            .expect("read"),
            document
        );
    }
}

#[test]
fn a_list_of_plain_values_given_to_a_method_that_takes_another_list_is_the_list_literal_python_reads()
 {
    // Python takes `[1, 2]` given where it takes another list or the indices to gather as the list
    // literal that `pl.lit([1, 2])` is, a scalar, and not as two integer expressions.
    for (plain, explicit) in [
        (
            "lf.with_columns(pl.col(\"a\").list.set_union([1, 2]))\n",
            "lf.with_columns(pl.col(\"a\").list.set_union(pl.lit([1, 2])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").list.set_difference([\"x\", None]))\n",
            "lf.with_columns(pl.col(\"a\").list.set_difference(pl.lit([\"x\", None])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").list.set_intersection([1.5, 2]))\n",
            "lf.with_columns(pl.col(\"a\").list.set_intersection(pl.lit([1.5, 2])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").list.set_symmetric_difference([True, False]))\n",
            "lf.with_columns(pl.col(\"a\").list.set_symmetric_difference(pl.lit([True, False])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").list.concat([1, 2]))\n",
            "lf.with_columns(pl.col(\"a\").list.concat(pl.lit([1, 2])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").list.gather([0, 2], null_on_oob=True))\n",
            "lf.with_columns(pl.col(\"a\").list.gather(pl.lit([0, 2]), null_on_oob=True))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").arr.dot([1, 2]))\n",
            "lf.with_columns(pl.col(\"a\").arr.dot(pl.lit([1, 2]).list.to_array(2)))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").str.contains_any([\"x\", \"y\"]))\n",
            "lf.with_columns(pl.col(\"a\").str.contains_any(pl.lit([\"x\", \"y\"])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").bin.find_many([\"x\", \"y\"]))\n",
            "lf.with_columns(pl.col(\"a\").bin.find_many(pl.lit([\"x\", \"y\"])))\n",
        ),
        (
            "lf.with_columns(pl.col(\"a\").str.replace_many([\"x\", \"y\"], [\"1\", \"2\"]))\n",
            "lf.with_columns(pl.col(\"a\").str.replace_many(pl.lit([\"x\", \"y\"]), pl.lit([\"1\", \"2\"])))\n",
        ),
    ] {
        let from_plain = read(plain, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{plain}: {problem:?}"));
        let from_explicit = read(explicit, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{explicit}: {problem:?}"));
        assert_eq!(from_plain, from_explicit, "{plain}");
        assert_eq!(write(&from_plain).expect("written"), explicit);
    }
}

#[test]
fn a_list_given_to_concat_that_holds_an_expression_is_still_several_values() {
    let text = "lf.with_columns(pl.col(\"a\").list.concat([pl.col(\"b\"), 1]))\n";
    let document = read(text, TimeZonePolicy::Validate).expect("read");
    assert_eq!(write(&document).expect("written"), text);
}

#[test]
fn a_list_of_strings_given_to_concat_is_refused_and_never_read_as_a_list_literal() {
    // Python reads a list whose first item is a string as columns to concatenate, and only a list
    // of other plain values as one more list. The reader takes no string as a column name, so it
    // refuses `["b", "c"]` as a string where an expression goes, and does not read it as a list
    // literal, which would be another meaning than Python's.
    let refused = read(
        "lf.with_columns(pl.col(\"a\").list.concat([\"b\", \"c\"]))\n",
        TimeZonePolicy::Validate,
    )
    .expect_err("a list of texts is no list of columns");
    assert!(
        matches!(refused.problem(), Problem::StringForAnExpression),
        "{:?}",
        refused.problem()
    );
    // The columns it stands for, written as columns, are read, and are no list literal.
    let columns = "lf.with_columns(pl.col(\"a\").list.concat([pl.col(\"b\"), pl.col(\"c\")]))\n";
    let explicit_list = "lf.with_columns(pl.col(\"a\").list.concat(pl.lit([\"b\", \"c\"])))\n";
    let columns = read(columns, TimeZonePolicy::Validate).expect("read");
    let explicit_list = read(explicit_list, TimeZonePolicy::Validate).expect("read");
    assert_ne!(columns, explicit_list);
    // A first item that is an integer makes the whole list one list literal, a string among the
    // rest too.
    let integer_first = read(
        "lf.with_columns(pl.col(\"a\").list.concat([1, \"b\"]))\n",
        TimeZonePolicy::Validate,
    )
    .expect("read");
    let written = write(&integer_first).expect("written");
    assert_eq!(
        written,
        "lf.with_columns(pl.col(\"a\").list.concat(pl.lit([1, \"b\"])))\n"
    );
}

/// The ten frame aggregates, each as the editor adds it and as Python writes it: a step with no
/// argument writes `lf.max()`, and reading the text gives the step the editor added back.
#[test]
fn a_frame_aggregate_the_editor_adds_writes_as_python_calls_it_and_reads_back() {
    for name in [
        "max",
        "min",
        "mean",
        "median",
        "sum",
        "std",
        "var",
        "null_count",
        "count",
    ] {
        let document = added(
            &Document::new(Vec::new()).expect("no steps"),
            0,
            &format!("LazyFrame.{name}"),
        );
        let text = write(&document).expect("written");
        assert_eq!(text, format!("lf.{name}()\n"), "{name}");
        assert_eq!(
            read(&text, TimeZonePolicy::Validate).expect("read"),
            document,
            "{name}"
        );
    }
}

/// A choice is written by its keyword, and each option is read from the
/// positions and the names Python takes them in.
#[test]
fn a_frame_aggregate_given_its_options_is_written_and_read_as_python_takes_them() {
    for (text, again) in [
        ("lf.std(0)", "lf.std(0)\n"),
        ("lf.var(ddof=3)", "lf.var(3)\n"),
        ("lf.quantile(0.25)", "lf.quantile(0.25)\n"),
        (
            "lf.quantile(0.25, \"linear\")",
            "lf.quantile(0.25, interpolation=\"linear\")\n",
        ),
        (
            "lf.quantile(pl.col(\"a\").max(), interpolation=\"midpoint\")",
            "lf.quantile(pl.col(\"a\").max(), interpolation=\"midpoint\")\n",
        ),
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(document.steps().len(), 1, "{text}");
        let written = write(&document).expect("written");
        assert_eq!(written, again, "{text}");
        assert_eq!(
            read(&written, TimeZonePolicy::Validate).expect("read"),
            document,
            "{text}"
        );
    }
}

/// A list of keys and a Boolean for each key are written as Python takes them, for `top_k` and
/// `bottom_k`, `top_k_by` and `bottom_k_by`, and `arg_sort_by`, which gives the indices of the
/// sorted rows, and read back as the document they were written from.
#[test]
fn lists_of_keys_and_booleans_are_written_and_read_as_python_takes_them() {
    for text in [
        "lf.top_k(2, by=[pl.col(\"a\"), pl.col(\"b\")], reverse=[True, False])\n",
        "lf.bottom_k(2, by=pl.col(\"a\"), reverse=True)\n",
        "lf.select(pl.col(\"a\").top_k_by([pl.col(\"a\"), pl.col(\"b\")], k=2, reverse=[False, True]))\n",
        "lf.select(pl.col(\"a\").bottom_k_by(pl.col(\"b\"), k=3, reverse=True))\n",
        "lf.select(\n    pl.arg_sort_by(\n        pl.col(\"a\"),\n        pl.col(\"b\"),\n        descending=[True, False],\n        nulls_last=[False, True],\n    ),\n)\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
    // One key is read as the same step when it is given as a list of one.
    let listed = "lf.bottom_k(2, by=[pl.col(\"a\")], reverse=True)\n";
    let alone = "lf.bottom_k(2, by=pl.col(\"a\"), reverse=True)\n";
    assert_eq!(
        read(listed, TimeZonePolicy::Validate).expect("read"),
        read(alone, TimeZonePolicy::Validate).expect("read")
    );
}

/// A list of Booleans is read as the list it is, whatever its length: the walk, and not the
/// reader, refuses a list that is not one Boolean for each key.
#[test]
fn a_list_of_booleans_of_another_length_is_read_and_left_to_the_walk() {
    let text = "lf.top_k(2, by=[pl.col(\"a\"), pl.col(\"b\")], reverse=[True])\n";
    let document = read(text, TimeZonePolicy::Validate).expect("read");
    assert_eq!(write(&document).expect("written"), text);
}

/// The steps that fill, shift, clear and uniquify a table, each as Python takes its options: the
/// count and the fill of a shift, a numeric literal written alone as the value of a fill, and the
/// keys of a unique as a list. Reading what is written gives the same document back.
#[test]
fn the_frame_fills_are_written_and_read_as_python_takes_them() {
    for (text, again) in [
        ("lf.shift()", "lf.shift()\n"),
        ("lf.shift(2)", "lf.shift(2)\n"),
        ("lf.shift(n=-1)", "lf.shift(-1)\n"),
        ("lf.shift(2, fill_value=0)", "lf.shift(2, fill_value=0)\n"),
        ("lf.fill_null(0)", "lf.fill_null(0)\n"),
        ("lf.fill_null(value=0.5)", "lf.fill_null(0.5)\n"),
        (
            "lf.fill_null(0, matches_supertype=False)",
            "lf.fill_null(0, matches_supertype=False)\n",
        ),
        (
            "lf.fill_null(strategy=\"forward\", limit=1)",
            "lf.fill_null(strategy=\"forward\", limit=1)\n",
        ),
        ("lf.clear()", "lf.clear()\n"),
        ("lf.clear(2)", "lf.clear(2)\n"),
        ("lf.unique()", "lf.unique()\n"),
        (
            "lf.unique(pl.col(\"a\"), keep=\"last\", maintain_order=True)",
            "lf.unique(pl.col(\"a\"), keep=\"last\", maintain_order=True)\n",
        ),
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(document.steps().len(), 1, "{text}");
        let written = write(&document).expect("written");
        assert_eq!(written, again, "{text}");
        assert_eq!(
            read(&written, TimeZonePolicy::Validate).expect("read"),
            document,
            "{text}"
        );
    }
}

/// The steps that reshape a table, each as Python takes them: the pairs of a column and a dtype of
/// a cast as a dict, and the one dtype of every column as a dtype, the columns of an explode and an
/// unnest as names, and the names an unpivot adds as keywords. Reading what is written gives the
/// same document back.
#[test]
fn the_frame_reshapes_are_written_and_read_as_python_takes_them() {
    for (text, again) in [
        (
            "lf.cast({\"a\": pl.Float64, \"b\": pl.String})",
            "lf.cast({\"a\": pl.Float64, \"b\": pl.String})\n",
        ),
        ("lf.cast(pl.Int8)", "lf.cast(pl.Int8)\n"),
        (
            "lf.cast(pl.Int8, strict=False)",
            "lf.cast(pl.Int8, strict=False)\n",
        ),
        ("lf.cast({})", "lf.cast({})\n"),
        ("lf.explode(\"l\")", "lf.explode(\"l\")\n"),
        (
            "lf.explode(\"l\", \"m\", empty_as_null=True, keep_nulls=False)",
            "lf.explode(\"l\", \"m\", empty_as_null=True, keep_nulls=False)\n",
        ),
        ("lf.unnest()", "lf.unnest()\n"),
        (
            "lf.unnest(\"s\", \"t\", separator=\".\")",
            "lf.unnest(\"s\", \"t\", separator=\".\")\n",
        ),
        ("lf.unpivot()", "lf.unpivot()\n"),
        (
            "lf.unpivot([\"a\", \"b\"], index=[\"k\"], variable_name=\"which\", value_name=\"what\")",
            "lf.unpivot([\"a\", \"b\"], index=\"k\", variable_name=\"which\", value_name=\"what\")\n",
        ),
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(document.steps().len(), 1, "{text}");
        let written = write(&document).expect("written");
        assert_eq!(written, again, "{text}");
        assert_eq!(
            read(&written, TimeZonePolicy::Validate).expect("read"),
            document,
            "{text}"
        );
    }
}

/// A cast takes a dict of dtypes keyed by column name or one dtype, and nothing else: what is
/// neither is refused where it is written.
#[test]
fn a_cast_of_what_is_neither_pairs_nor_a_dtype_is_refused_where_it_is_written() {
    for text in ["lf.cast(1)", "lf.cast([\"a\"])", "lf.cast({\"a\": 1})"] {
        assert!(read(text, TimeZonePolicy::Validate).is_err(), "{text}");
    }
}

#[test]
fn the_steps_that_remove_gather_and_run_in_order_are_written_as_python_takes_them_and_read_back() {
    for text in [
        "lf.remove(pl.col(\"a\").gt(1))\n",
        "lf.remove(pl.col(\"a\").gt(1), pl.col(\"b\").is_null(), c=2)\n",
        "lf.remove(a=1, b=2)\n",
        "lf.gather([0, 2])\n",
        "lf.gather([0, 2], null_on_oob=True)\n",
        "lf.gather([-1, 2])\n",
        "lf.gather([])\n",
        "lf.gather(pl.col(\"i\"))\n",
        "lf.select_seq(pl.col(\"a\"), x=pl.col(\"b\").add(1))\n",
        "lf.with_columns_seq(pl.col(\"a\").add(1), x=pl.col(\"b\"))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text);
        assert_eq!(
            read(
                &write(&document).expect("written"),
                TimeZonePolicy::Validate
            )
            .expect("read"),
            document
        );
    }
}

/// Python makes `Series("", indices, dtype=Int64)` of any list, so a list that holds a null is
/// valid there; a document holds no null among the integers of a list, and the reader refuses it.
#[test]
fn a_list_of_anything_but_integers_given_to_gather_is_refused_at_the_item() {
    for (text, end, words) in [
        (
            "lf.gather([0.5, 1])",
            15,
            "`indices` takes an integer, not a float",
        ),
        (
            "lf.gather([\"a\"])",
            15,
            "`indices` takes an integer, not a string",
        ),
        (
            "lf.gather([True])",
            16,
            "`indices` takes an integer, not a Boolean",
        ),
        (
            "lf.gather([[0]])",
            15,
            "`indices` takes an integer, not a list",
        ),
        (
            "lf.gather([None, 1])",
            16,
            "`indices` takes an integer, not a Boolean",
        ),
    ] {
        refused(
            text,
            (1, 12, end),
            |problem| {
                matches!(problem, Problem::Refused(refusal)
                    if refusal.location().path() == [Segment::Parameter("indices".to_owned()), Segment::Item(0)])
            },
            words,
        );
    }
}

/// `alias` and each method of `name` are written as Python calls them, `literal` of `replace` by
/// its keyword where a Boolean is given, and read back as the document they were written from,
/// with the characters that a string literal escapes or a replacement string reads: a quote, a
/// backslash and a dollar sign.
#[test]
fn alias_and_the_methods_of_name_are_written_as_python_calls_them_and_read_back() {
    for text in [
        "lf.select(pl.col(\"a\").alias(\"b\"))\n",
        "lf.select(pl.col(\"a\").name.keep())\n",
        "lf.select(pl.col(\"a\").name.prefix(\"p_\"))\n",
        "lf.select(pl.col(\"a\").name.suffix(\"_s\"))\n",
        "lf.select(pl.col(\"a\").name.strip_prefix(\"p_\"))\n",
        "lf.select(pl.col(\"a\").name.strip_suffix(\"_s\"))\n",
        "lf.select(pl.col(\"a\").name.to_lowercase())\n",
        "lf.select(pl.col(\"a\").name.to_uppercase())\n",
        "lf.select(pl.col(\"a\").name.replace(\"(a)\", \"$1$1\"))\n",
        "lf.select(pl.col(\"a\").name.replace(\"a\", \"b\", literal=True))\n",
        "lf.select(pl.col(\"s\").name.prefix_fields(\"p_\"))\n",
        "lf.select(pl.col(\"s\").name.suffix_fields(\"_s\"))\n",
        "lf.select(pl.col(\"a\").alias(\"b\").name.prefix(\"p_\").name.keep())\n",
        "lf.select(pl.col(\"a\").alias(\"q\\\"x\"))\n",
        "lf.select(pl.col(\"a\").alias(\"q\\\\x\"))\n",
        "lf.select(pl.col(\"a\").alias(\"$1\"))\n",
        "lf.select(pl.col(\"a\").name.prefix(\"q\\\"x\"))\n",
        "lf.select(pl.col(\"a\").name.prefix(\"q\\\\x\"))\n",
        "lf.select(pl.col(\"a\").name.prefix(\"$1\"))\n",
        "lf.select(pl.col(\"a\").name.replace(\"q\\\"x\", \"b\", literal=True))\n",
        "lf.select(pl.col(\"a\").name.replace(\"q\\\\x\", \"\\\\\\\"$1\", literal=True))\n",
        "lf.select(pl.col(\"a\").name.replace(\"$1\", \"$2\", literal=True))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
        assert_eq!(
            read(
                &write(&document).expect("written"),
                TimeZonePolicy::Validate
            )
            .expect("read"),
            document,
            "{text}"
        );
    }
}

#[test]
fn the_methods_of_name_that_take_a_python_function_are_refused_with_their_reason() {
    refused(
        "lf.select(pl.col(\"a\").name.map(1))",
        (1, 23, 31),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.name.map",
                    reason: Reason::TakesPythonFunction
                }
            )
        },
        "it takes a Python function",
    );
    refused(
        "lf.select(pl.col(\"a\").name.map_fields(1))",
        (1, 23, 38),
        |problem| {
            matches!(
                problem,
                Problem::LeftOut {
                    id: "Expr.name.map_fields",
                    reason: Reason::TakesPythonFunction
                }
            )
        },
        "it takes a Python function",
    );
}

/// The six functions that name the column they give, or select columns by index, are written as
/// Python calls them: the name of `row_index` and the count and the dtype of `ones` and `zeros` as
/// they are given, the dtype by its keyword, `first` and `last` bare or given names, and the
/// indices of `nth` with `strict` by its keyword where it is given; each is read back as the
/// document it was written from.
#[test]
fn the_functions_that_name_a_column_or_select_it_by_index_are_written_as_python_calls_them_and_read_back()
 {
    for text in [
        "lf.select(pl.row_index())\n",
        "lf.select(pl.row_index(\"i\"))\n",
        "lf.select(pl.row_index(\"q\\\"x\").name.prefix(\"p_\"))\n",
        "lf.select(pl.ones(2))\n",
        "lf.select(pl.ones(2, dtype=pl.Int8))\n",
        "lf.select(pl.zeros(pl.len(), dtype=pl.String))\n",
        "lf.select(pl.zeros(3, dtype=pl.List(pl.Int64)))\n",
        "lf.select(pl.ones(2, dtype=pl.Float32).alias(\"z\"))\n",
        "lf.select(pl.first())\n",
        "lf.select(pl.last())\n",
        "lf.select(pl.first(\"a\"))\n",
        "lf.select(pl.last(\"a\", \"b\"))\n",
        "lf.select(pl.nth(0))\n",
        "lf.select(pl.nth(1, -1))\n",
        "lf.select(pl.nth(0, strict=False))\n",
        "lf.select(pl.nth(2, 9, strict=True))\n",
        "lf.select(pl.nth())\n",
        "lf.select(pl.nth(1).name.keep())\n",
        "lf.select(pl.first().is_null())\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
        assert_eq!(
            read(
                &write(&document).expect("written"),
                TimeZonePolicy::Validate
            )
            .expect("read back"),
            document,
            "{text}"
        );
    }
}

/// `eager` of `ones` and `zeros` is in the signature, as it is for `repeat`, so the text form reads
/// and writes it as any other keyword, and the step that holds it is refused where it is built, not
/// where it is read: `lf.select(pl.ones(2, eager=True))` is read back as the document it was
/// written from.
#[test]
fn eager_of_ones_and_zeros_is_read_and_written_as_a_keyword_and_left_to_the_step_to_refuse() {
    for text in [
        "lf.select(pl.ones(2, eager=True))\n",
        "lf.select(pl.zeros(2, eager=False))\n",
        "lf.select(pl.ones(2, dtype=pl.Int8, eager=True))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// `is_sorted`, `get`, `rle`, `to_physical` and `arr.reverse` are written as the Polars calls they
/// are and read back as the document they were written from, a Boolean parameter set to `None`
/// written `None`, one that is left out left out, and an index written alone as an integer.
#[test]
fn the_five_value_methods_are_written_and_read_back_as_the_calls_python_makes() {
    for text in [
        "lf.select(pl.col(\"a\").is_sorted())\n",
        "lf.select(pl.col(\"a\").is_sorted(descending=True))\n",
        "lf.select(pl.col(\"a\").is_sorted(descending=None, nulls_last=False))\n",
        "lf.select(pl.col(\"a\").is_sorted(nulls_last=None))\n",
        "lf.select(pl.col(\"a\").get(1))\n",
        "lf.select(pl.col(\"a\").get(-1, null_on_oob=True))\n",
        "lf.select(pl.col(\"a\").get(pl.col(\"b\").first()))\n",
        "lf.select(pl.col(\"a\").rle())\n",
        "lf.select(pl.col(\"a\").rle().struct.field(\"len\"))\n",
        "lf.select(pl.col(\"a\").to_physical())\n",
        "lf.select(pl.col(\"a\").arr.reverse())\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// `explode`, `list.explode` and `arr.explode` are written as the Polars calls they are, each
/// Boolean parameter as the keyword Python takes it by and left out where the call leaves it to
/// its default, and read back as the document they were written from.
#[test]
fn the_explodes_are_written_and_read_back_as_the_calls_python_makes() {
    for text in [
        "lf.select(pl.col(\"a\").explode())\n",
        "lf.select(pl.col(\"a\").explode(empty_as_null=True))\n",
        "lf.select(pl.col(\"a\").explode(keep_nulls=False))\n",
        "lf.select(pl.col(\"a\").explode(empty_as_null=True, keep_nulls=False))\n",
        "lf.select(pl.first().explode())\n",
        "lf.select(pl.nth(1).explode(keep_nulls=False))\n",
        "lf.select(pl.col(\"a\").list.explode())\n",
        "lf.select(pl.col(\"a\").list.explode(empty_as_null=True))\n",
        "lf.select(pl.col(\"a\").list.explode(keep_nulls=False))\n",
        "lf.select(pl.col(\"a\").list.explode(empty_as_null=True, keep_nulls=False))\n",
        "lf.select(pl.col(\"a\").arr.explode())\n",
        "lf.select(pl.col(\"a\").arr.explode(empty_as_null=True, keep_nulls=False))\n",
        "lf.select(pl.col(\"a\").list.explode().sum())\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// `set_sorted` and `shuffle` are written as the Polars calls they are, each Boolean parameter of
/// `set_sorted` as the keyword Python takes it by and left out where the call leaves it to its
/// default, the seed of `shuffle` left out where it is `None` and written alone as the integer it
/// is where it is set (it is Python's first parameter, so a keyword is read as the same call and
/// written as the integer), at a column named and at a column selected by its index, and read back
/// as the document they were written from.
#[test]
fn set_sorted_and_shuffle_are_written_and_read_back_as_the_calls_python_makes() {
    for text in [
        "lf.select(pl.col(\"a\").set_sorted())\n",
        "lf.select(pl.col(\"a\").set_sorted(descending=True))\n",
        "lf.select(pl.col(\"a\").set_sorted(nulls_last=True))\n",
        "lf.select(pl.col(\"a\").set_sorted(descending=True, nulls_last=True))\n",
        "lf.select(pl.col(\"a\").set_sorted(descending=False, nulls_last=True))\n",
        "lf.select(pl.first().set_sorted(descending=True))\n",
        "lf.select(pl.nth(1).set_sorted(nulls_last=True))\n",
        "lf.select(pl.col(\"a\").set_sorted().max())\n",
        "lf.select(pl.col(\"a\").shuffle())\n",
        "lf.select(pl.col(\"a\").shuffle(1))\n",
        "lf.select(pl.first().shuffle(0))\n",
        "lf.select(pl.nth(1).shuffle(12345))\n",
        "lf.select(pl.col(\"a\").shuffle(7).first())\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
    let by_keyword = read(
        "lf.select(pl.col(\"a\").shuffle(seed=1))\n",
        TimeZonePolicy::Validate,
    )
    .expect("the keyword is read");
    assert_eq!(
        write(&by_keyword).expect("written"),
        "lf.select(pl.col(\"a\").shuffle(1))\n"
    );
}

/// `reinterpret` is written as the Polars call it is, `signed` and `dtype` each by the keyword
/// Python takes it by, at a column named and at a column selected by its index, and read back as
/// the document it was written from. A `signed` written as `None` is written as it is, beside a
/// `dtype` and alone, and a call that gives neither is written as it is read, for it is the walk
/// and not the text form that refuses it.
#[test]
fn reinterpret_is_written_and_read_back_as_the_call_python_makes() {
    for text in [
        "lf.select(pl.col(\"a\").reinterpret(signed=True))\n",
        "lf.select(pl.col(\"a\").reinterpret(signed=False))\n",
        "lf.select(pl.col(\"a\").reinterpret(dtype=pl.UInt64))\n",
        "lf.select(pl.col(\"a\").reinterpret(dtype=pl.Float32))\n",
        "lf.select(pl.col(\"a\").reinterpret(signed=None, dtype=pl.UInt64))\n",
        "lf.select(pl.col(\"a\").reinterpret(signed=None))\n",
        "lf.select(pl.first().reinterpret(signed=False))\n",
        "lf.select(pl.nth(1).reinterpret(dtype=pl.Int8))\n",
        "lf.select(pl.col(\"a\").reinterpret(signed=False).sum())\n",
        "lf.select(pl.col(\"a\").reinterpret())\n",
        "lf.select(pl.col(\"a\").reinterpret(signed=True, dtype=pl.Int64))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// `sample` and `list.sample` are written as the Polars calls they are, `n` by position where it
/// is first and every other parameter by the keyword Python takes it by, and read back as the
/// document they were written from. A call that gives both `n` and a `fraction` is written as it
/// is read, for it is the walk and not the text form that refuses it.
#[test]
fn sample_and_list_sample_are_written_and_read_back_as_the_calls_python_makes() {
    for text in [
        "lf.select(pl.col(\"a\").sample())\n",
        "lf.select(pl.col(\"a\").sample(2))\n",
        "lf.select(pl.col(\"a\").sample(fraction=0.5))\n",
        "lf.select(pl.col(\"a\").sample(2, with_replacement=True))\n",
        "lf.select(pl.col(\"a\").sample(2, shuffle=False, seed=1))\n",
        "lf.select(pl.col(\"a\").sample(shuffle=None))\n",
        "lf.select(pl.col(\"a\").sample(seed=0))\n",
        "lf.select(pl.col(\"a\").sample(2, fraction=0.5))\n",
        "lf.select(pl.first().sample(1))\n",
        "lf.select(pl.nth(1).sample(fraction=1.0))\n",
        "lf.select(pl.col(\"a\").list.sample())\n",
        "lf.select(pl.col(\"a\").list.sample(2, with_replacement=True))\n",
        "lf.select(pl.col(\"a\").list.sample(fraction=0.5, seed=1))\n",
        "lf.select(pl.col(\"a\").list.sample(2, fraction=0.5))\n",
        "lf.select(pl.first().list.sample(1))\n",
        "lf.select(pl.nth(1).list.sample(fraction=1.0))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// `set_sorted` is written and read as Python takes it: one name or a list in `column`, further
/// names by position, and each Boolean parameter as one Boolean or a list, by its keyword. A name
/// of the form `^...$` is written as the name it is.
#[test]
fn set_sorted_is_written_and_read_back_in_each_of_its_forms() {
    for text in [
        "lf.set_sorted(\"a\")\n",
        "lf.set_sorted([\"a\", \"b\"])\n",
        "lf.set_sorted([])\n",
        "lf.set_sorted([], \"b\")\n",
        "lf.set_sorted(\"a\", \"b\", \"a\")\n",
        "lf.set_sorted([\"a\", \"b\"], \"c\", descending=True)\n",
        "lf.set_sorted(\"^a$\", nulls_last=True)\n",
        "lf.set_sorted(\"a\", \"b\", descending=[True, False], nulls_last=[False])\n",
        "lf.set_sorted(\"a\", descending=False, nulls_last=[True])\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(document.steps().len(), 1, "{text}");
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// The steps that take a second table are written as the Polars calls they are, the table as the
/// name it is connected by, one key as its name and several as a list, and read back as the
/// document they were written from.
#[test]
fn merge_sorted_and_update_are_written_and_read_back_as_the_calls_python_makes() {
    for text in [
        "lf.merge_sorted(other, \"a\")\n",
        "lf.merge_sorted(other, [\"a\", \"b\"], maintain_order=True)\n",
        "lf.update(other)\n",
        "lf.update(other, on=\"a\")\n",
        "lf.update(other, on=\"a\", how=\"full\", include_nulls=True, maintain_order=\"right\")\n",
        "lf.update(other, how=\"inner\", left_on=[\"a\", \"b\"], right_on=[\"c\", \"d\"])\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
    // Python takes `on` and `how` by position too.
    let by_position = read(
        "lf.update(other, \"a\", \"inner\")\n",
        TimeZonePolicy::Validate,
    )
    .expect("the positions are read");
    assert_eq!(
        write(&by_position).expect("written"),
        "lf.update(other, on=\"a\", how=\"inner\")\n"
    );
}

/// `str.json_decode` is written and read as Python takes it, with its one `dtype`, by position
/// or by name. Python's removed `infer_schema_length` is not read.
#[test]
fn json_decode_is_written_and_read_back_as_the_call_python_makes() {
    for text in [
        "lf.select(pl.col(\"a\").str.json_decode(pl.Int64))\n",
        "lf.select(pl.col(\"a\").str.json_decode(pl.List(pl.String)))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
    let by_name = read(
        "lf.select(pl.col(\"a\").str.json_decode(dtype=pl.Int64))\n",
        TimeZonePolicy::Validate,
    )
    .expect("the name is read");
    assert_eq!(
        write(&by_name).expect("written"),
        "lf.select(pl.col(\"a\").str.json_decode(pl.Int64))\n"
    );
    let removed = "lf.select(pl.col(\"a\").str.json_decode(infer_schema_length=1))\n";
    assert!(read(removed, TimeZonePolicy::Validate).is_err());
}

/// `match_to_schema` is written and read as Python takes it: the schema as a dict of dtypes by
/// column, and each policy as a keyword. A policy for one column, given as a dict, is not read.
#[test]
fn match_to_schema_is_written_and_read_back_as_the_call_python_makes() {
    for text in [
        "lf.match_to_schema({\"a\": pl.Int64, \"b\": pl.List(pl.String)})\n",
        "lf.match_to_schema({})\n",
        "lf.match_to_schema({\"a\": pl.Int64}, missing_columns=\"insert\", extra_columns=\"ignore\")\n",
        "lf.match_to_schema({\"a\": pl.Int64}, integer_cast=\"upcast\", float_cast=\"upcast\")\n",
        "lf.match_to_schema(\n    {\"a\": pl.Int64},\n    missing_struct_fields=\"insert\",\n    extra_struct_fields=\"ignore\",\n)\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
    let per_column = "lf.match_to_schema({\"a\": pl.Int64}, integer_cast={\"a\": \"upcast\"})\n";
    assert!(read(per_column, TimeZonePolicy::Validate).is_err());
}

#[test]
fn a_count_of_unit_boundaries_is_written_as_python_calls_it_and_read_back() {
    let text = "lf.with_columns(pl.date_diff(pl.col(\"start\"), pl.col(\"end\"), \"day\"))\n";
    let document = read(text, TimeZonePolicy::Validate).expect("read");
    assert_eq!(write(&document).expect("written"), text);
}

#[test]
fn a_range_for_each_row_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.with_columns(pl.date_ranges(pl.col(\"a\"), pl.col(\"b\"), interval=\"1d\", closed=\"left\"))\n",
        "lf.with_columns(\n    pl.datetime_ranges(pl.col(\"a\"), pl.col(\"b\"), interval=\"1h\", time_unit=\"ms\"),\n)\n",
        "lf.with_columns(pl.time_ranges(end=pl.col(\"b\"), interval=\"30m\"))\n",
        "lf.with_columns(\n    pl.int_ranges(pl.col(\"a\"), end=pl.col(\"b\"), step=pl.col(\"c\"), dtype=pl.Int8),\n)\n",
        "lf.with_columns(pl.linear_spaces(pl.col(\"a\"), pl.col(\"b\"), 3, as_array=True))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        let written = write(&document).expect("written");
        assert_eq!(
            read(&written, TimeZonePolicy::Validate).expect("read"),
            document,
            "{written}"
        );
        assert_eq!(written, text);
    }
}

/// `join_asof` is written as the call Python makes of it, with each parameter by name but `other`,
/// and read back as the document it was written from.
#[test]
fn join_asof_is_written_and_read_back_as_the_call_python_makes() {
    for text in [
        "lf.join_asof(other, on=pl.col(\"a\"))\n",
        "lf.join_asof(\n    other,\n    left_on=pl.col(\"a\"),\n    right_on=pl.col(\"b\"),\n    strategy=\"nearest\",\n    tolerance=2,\n)\n",
        "lf.join_asof(other, on=pl.col(\"a\"), by=\"g\", tolerance=\"1d\", coalesce=False)\n",
        "lf.join_asof(\n    other,\n    on=pl.col(\"a\"),\n    by_left=[\"g\", \"h\"],\n    by_right=[\"i\", \"j\"],\n    suffix=\"_x\",\n    tolerance=1.5,\n)\n",
        "lf.join_asof(\n    other,\n    on=pl.col(\"a\"),\n    allow_parallel=False,\n    force_parallel=True,\n    allow_exact_matches=False,\n    check_sortedness=False,\n)\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

#[test]
fn a_list_of_the_values_of_a_row_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.with_columns(pl.list(pl.col(\"a\")))\n",
        "lf.with_columns(pl.list(pl.col(\"a\"), pl.col(\"b\"), pl.col(\"c\")))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(write(&document).expect("written"), text);
    }
}

#[test]
fn repeat_by_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.with_columns(pl.col(\"a\").repeat_by(pl.col(\"n\")))\n",
        "lf.with_columns(pl.col(\"a\").repeat_by(2))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(write(&document).expect("written"), text);
    }
}

/// `all`, `exclude` and `Expr.exclude` are written as Python calls them: `all` bare or given names
/// with `ignore_nulls` by its keyword, and `exclude` with each name by position; each is read back
/// as the document it was written from. `pl.exclude` given dtypes is left out.
#[test]
fn the_selections_are_written_as_python_calls_them_and_read_back() {
    for text in [
        "lf.select(pl.all())\n",
        "lf.select(pl.all(ignore_nulls=False))\n",
        "lf.select(pl.all(\"a\"))\n",
        "lf.select(pl.all(\"a\", \"b\", ignore_nulls=False))\n",
        "lf.select(pl.exclude(\"a\"))\n",
        "lf.select(pl.exclude(\"a\", \"^b$\"))\n",
        "lf.select(pl.exclude([\"a\", \"b\"]))\n",
        "lf.select(pl.exclude([]))\n",
        "lf.select(pl.all().exclude(\"a\"))\n",
        "lf.select(pl.col(\"a\", \"b\").exclude(\"a\", \"zz\").name.keep())\n",
        "lf.select(pl.col(\"*\").exclude(\"a\").exclude(\"b\"))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

/// A field of a `Struct` by its index is written as the method call `struct.__getitem__(index)`,
/// for the notation has no subscripts, and read back as `Expr.struct.__getitem__`.
#[test]
fn a_field_by_its_index_is_written_as_a_method_call_and_read_back() {
    for text in [
        "lf.select(pl.col(\"s\").struct.__getitem__(0))\n",
        "lf.select(pl.col(\"s\").struct.__getitem__(-1).alias(\"z\"))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

#[test]
fn reshape_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.select(pl.col(\"a\").reshape([2, 3]))\n",
        "lf.select(pl.col(\"a\").reshape([-1]))\n",
        "lf.select(pl.col(\"a\").reshape([]))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(write(&document).expect("written"), text);
    }
}

#[test]
fn a_single_integer_for_the_dimensions_of_reshape_is_refused_as_python_refuses_it() {
    for (text, at) in [
        ("lf.select(pl.col(\"a\").reshape(-1))", (1, 31, 33)),
        ("lf.select(pl.col(\"a\").reshape(3))", (1, 31, 32)),
    ] {
        refused(
            text,
            at,
            |problem| {
                matches!(
                    problem,
                    Problem::Form {
                        expects: "a list of integers",
                        found: "an integer"
                    }
                )
            },
            "a list of integers",
        );
    }
}

#[test]
fn hist_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.select(pl.col(\"a\").hist())\n",
        "lf.select(pl.col(\"a\").hist([0, 2.5, None]))\n",
        "lf.select(pl.col(\"a\").hist(pl.col(\"b\")))\n",
        "lf.select(pl.col(\"a\").hist(bin_count=3, include_category=True, include_breakpoint=True))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(write(&document).expect("written"), text);
    }
}

#[test]
fn an_expression_among_the_edges_of_a_histogram_is_refused_as_no_numeric_value() {
    refused(
        "lf.select(pl.col(\"a\").hist([pl.col(\"a\")]))",
        (1, 29, 40),
        |problem| {
            matches!(
                problem,
                Problem::Form {
                    expects: "an integer, a float or None",
                    ..
                }
            )
        },
        "an integer, a float or None",
    );
}

#[test]
fn item_of_a_column_and_of_each_sub_list_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.select(pl.col(\"a\").item())\n",
        "lf.select(pl.col(\"a\").item(allow_empty=True))\n",
        "lf.select(pl.col(\"a\").list.item())\n",
        "lf.select(pl.col(\"a\").list.item(allow_empty=True))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

#[test]
fn interpolate_of_a_column_and_of_a_table_is_written_as_python_calls_it_and_read_back() {
    for text in [
        "lf.select(pl.col(\"a\").interpolate())\n",
        "lf.select(pl.col(\"a\").interpolate(\"nearest\"))\n",
        "lf.interpolate()\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
    }
}

#[test]
fn interpolate_by_a_key_is_written_as_python_calls_it_and_read_back() {
    let text = "lf.select(pl.col(\"a\").interpolate_by(pl.col(\"t\")))\n";
    let document = read(text, TimeZonePolicy::Validate)
        .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
    assert_eq!(write(&document).expect("written"), text, "{text}");
}

/// `rolling` of an expression is written as Polars writes it, the index column as the string that
/// names it and each duration as the string that holds it, and read back as the document it was
/// written from. A call that leaves `offset` and `closed` to their defaults writes neither.
#[test]
fn rolling_of_an_expression_is_written_and_read_back_as_the_call_python_makes() {
    for text in [
        "lf.select(pl.col(\"v\").sum().rolling(\"t\", period=\"2i\"))\n",
        "lf.select(pl.col(\"v\").rolling(\"t\", period=\"1d\", offset=\"-12h\", closed=\"both\"))\n",
        "lf.select(pl.len().rolling(\"t\", period=\"3i\", closed=\"none\").name.keep())\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate)
            .unwrap_or_else(|problem| panic!("{text}: {problem:?}"));
        assert_eq!(write(&document).expect("written"), text, "{text}");
        assert_eq!(
            read(
                &write(&document).expect("written"),
                TimeZonePolicy::Validate
            )
            .expect("read back"),
            document,
            "{text}"
        );
    }
    // Python takes the index by its name too.
    assert_eq!(
        read(
            "lf.select(pl.col(\"v\").rolling(index_column=\"t\", period=\"2i\"))\n",
            TimeZonePolicy::Validate
        )
        .expect("read"),
        read(
            "lf.select(pl.col(\"v\").rolling(\"t\", period=\"2i\"))\n",
            TimeZonePolicy::Validate
        )
        .expect("read")
    );
}

#[test]
fn a_body_is_written_as_an_expression_and_a_literal_alone_is_refused_there() {
    for text in [
        "lf.with_columns(pl.col(\"l\").list.eval(pl.element().add(1)))\n",
        "lf.with_columns(pl.col(\"l\").list.eval(pl.lit(1)))\n",
        "lf.with_columns(pl.col(\"l\").list.eval(pl.lit(True)))\n",
        "lf.with_columns(\n    pl.col(\"l\").list.eval(pl.element().list.eval(pl.element().mul(pl.col(\"n\")))),\n)\n",
        "lf.with_columns(pl.col(\"l\").list.eval(pl.element(), parallel=True))\n",
        "lf.with_columns(pl.col(\"l\").list.agg(pl.element().sum()))\n",
        "lf.with_columns(pl.col(\"l\").list.agg(pl.col(\"n\")))\n",
        "lf.with_columns(pl.col(\"l\").list.filter(pl.element().gt(1)))\n",
        "lf.with_columns(pl.col(\"v\").arr.eval(pl.element().add(1)))\n",
        "lf.with_columns(pl.col(\"v\").arr.eval(pl.element().sum(), as_list=True))\n",
        "lf.with_columns(pl.col(\"v\").arr.agg(pl.element().sum()))\n",
        "lf.with_columns(pl.col(\"n\").cumulative_eval(pl.element().sum()))\n",
        "lf.with_columns(pl.col(\"n\").cumulative_eval(pl.element().last(), min_samples=0))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(write(&document).expect("written"), text);
    }
    // Python Polars refuses a literal written alone as a body, of each method that takes one.
    for (method, column) in [
        ("list.eval", 39),
        ("list.agg", 38),
        ("list.filter", 41),
        ("arr.eval", 38),
        ("arr.agg", 37),
        ("cumulative_eval", 45),
    ] {
        for (written, width) in [("1", 1), ("1.5", 3), ("True", 4)] {
            refused(
                &format!("lf.with_columns(pl.col(\"l\").{method}({written}))"),
                (1, column, column + width),
                |problem| matches!(problem, Problem::LiteralForABody),
                "pl.lit(...)",
            );
        }
    }
}

#[test]
fn the_items_of_a_struct_body_and_field_are_written_as_python_writes_them() {
    for text in [
        "lf.with_columns(pl.col(\"s\").struct.eval(pl.field(\"x\"), pl.col(\"n\")))\n",
        "lf.with_columns(\n    pl.col(\"s\").struct.with_fields(pl.field([\"x\", \"y\"]), z=pl.field(\"x\").add(1)),\n)\n",
        "lf.with_columns(pl.col(\"s\").struct.eval(y=1))\n",
    ] {
        let document = read(text, TimeZonePolicy::Validate).expect("read");
        assert_eq!(write(&document).expect("written"), text);
    }
}
