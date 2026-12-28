//! A default parsed as a value, against Python's own literal syntax and against
//! every default the inventory writes.

use crate::{DefaultValue, Kind, ParameterDefault, Role, Shape, entries};

use super::inventory::items;

fn read(text: &str) -> DefaultValue {
    DefaultValue::from_python(text)
}

fn string(value: &str) -> DefaultValue {
    DefaultValue::String(value.to_owned())
}

#[test]
fn python_literals_are_parsed_as_python_writes_them() {
    // Each case is Python's syntax for the value on the right, from the language reference.
    let cases = [
        ("None", DefaultValue::Unset),
        ("True", DefaultValue::Boolean(true)),
        ("False", DefaultValue::Boolean(false)),
        ("()", DefaultValue::Empty),
        ("{}", DefaultValue::Empty),
        ("0", DefaultValue::Integer(0)),
        ("1", DefaultValue::Integer(1)),
        ("-1", DefaultValue::Integer(-1)),
        ("+7", DefaultValue::Integer(7)),
        ("1_000", DefaultValue::Integer(1000)),
        ("0.0", DefaultValue::Float(0.0)),
        ("0.001", DefaultValue::Float(0.001)),
        ("1e-09", DefaultValue::Float(1e-9)),
        ("2E3", DefaultValue::Float(2000.0)),
        ("-1.5", DefaultValue::Float(-1.5)),
        (".5", DefaultValue::Float(0.5)),
        ("1.", DefaultValue::Float(1.0)),
        ("1_0.2_5", DefaultValue::Float(10.25)),
        ("'auto'", string("auto")),
        ("\"auto\"", string("auto")),
        ("''", string("")),
        ("' '", string(" ")),
        ("'{}'", string("{}")),
        ("'m:m'", string("m:m")),
        // Python writes a string holding a double quote in single quotes, and the reverse.
        ("'\"'", string("\"")),
        ("\"it's\"", string("it's")),
        ("'it\\'s'", string("it's")),
        // Escapes Python writes for a new line and a backslash.
        ("'\\n'", string("\n")),
        ("'a\\\\b'", string("a\\b")),
        ("'\\t\\r'", string("\t\r")),
    ];
    for (python, expected) in cases {
        assert_eq!(read(python), expected, "{python}");
    }
}

#[test]
fn the_constant_python_names_math_e_is_parsed_as_the_float_it_is() {
    // `math.e` is Euler's number, the default of the base of a logarithm; Rust's constant of
    // the same float is the independent value.
    assert_eq!(read("math.e"), DefaultValue::Float(std::f64::consts::E));
}

#[test]
fn the_constants_of_the_lengths_that_scan_csv_infers_a_schema_from_are_parsed_as_their_integers() {
    // Python Polars defines `N_INFER_DEFAULT` as 100 in `datatypes/constants.py` and
    // `_N_INFER_FILES_DEFAULT` as 10 in `io/csv/functions.py`.
    assert_eq!(read("N_INFER_DEFAULT"), DefaultValue::Integer(100));
    assert_eq!(read("_N_INFER_FILES_DEFAULT"), DefaultValue::Integer(10));
}

#[test]
fn the_sentinel_no_default_is_parsed_as_a_parameter_that_is_not_given() {
    // Polars' signatures write `NO_DEFAULT` where `None` is a value that can be given, as the
    // `new` of a replacement is, and leave the parameter unset.
    assert_eq!(read("NO_DEFAULT"), DefaultValue::Unset);
    assert_eq!(read("no_default"), DefaultValue::Other);
}

#[test]
fn what_python_writes_otherwise_is_not_parsed_as_a_value() {
    let others = [
        // Names, attributes and calls.
        "DEFAULT_QUERY_OPT_FLAGS",
        "math.pi",
        "e",
        "Int64",
        "float('inf')",
        // Containers other than the empty `()` and `{}`.
        "(0.25, 0.5, 0.75)",
        "(16.0, 12.0)",
        "(True, 1)",
        "(True, False,)",
        "(True,False)",
        "(True)",
        "(,)",
        "(True, False",
        "[]",
        "[1]",
        "{'a': 1}",
        // Numeric literals this parser does not take: other bases, and beyond the types held.
        "0x10",
        "0b1",
        "1__0",
        "1_",
        "1e",
        "1e+",
        "9223372036854775808",
        "1e999",
        "1j",
        // String prefixes, concatenated literals, and escapes that are not parsed.
        "b'x'",
        "r'x'",
        "'a' 'b'",
        "'a'b'",
        "'\\x41'",
        "'\\u0041'",
        "'unfinished",
        "'",
        "\"",
        "",
        "--1",
        "- 1",
        "true",
        "none",
    ];
    for python in others {
        assert_eq!(read(python), DefaultValue::Other, "{python:?}");
    }
}

#[test]
fn a_tuple_of_booleans_is_read_as_its_items() {
    assert_eq!(
        read("(True, True, True, True, True, False, False)"),
        DefaultValue::Booleans(vec![true, true, true, true, true, false, false])
    );
    assert_eq!(read("(False,)"), DefaultValue::Booleans(vec![false]));
}

#[test]
fn the_limits_of_the_integer_type_are_read_and_beyond_them_is_not() {
    assert_eq!(read("9223372036854775807"), DefaultValue::Integer(i64::MAX));
    assert_eq!(
        read("-9223372036854775808"),
        DefaultValue::Integer(i64::MIN)
    );
    assert_eq!(read("-9223372036854775809"), DefaultValue::Other);
}

#[test]
fn a_required_parameter_has_the_default_of_none_given() {
    assert_eq!(ParameterDefault::Required.value(), DefaultValue::Required);
    assert_eq!(
        ParameterDefault::Python("1").value(),
        DefaultValue::Integer(1)
    );
}

#[test]
fn every_default_the_catalogue_writes_is_parsed_as_the_value_its_argument_kind_holds() {
    for entry in entries() {
        for parameter in entry.parameters() {
            let context = format!("{} {}", entry.id().as_str(), parameter.name());
            let value = parameter.default().value();
            match (parameter.kind(), &value) {
                // The dtype that `int_range`, `int_ranges`, `to_integer`, `ones` and `zeros` give
                // is the name Python writes, `Int64` or `Float64`, which is no value the engine
                // reads: the build gives it where the parameter is not.
                (Kind::Dtype, DefaultValue::Other) => {
                    assert!(
                        matches!(
                            (entry.id().as_str(), parameter.name()),
                            (
                                "polars.int_range"
                                    | "polars.int_ranges"
                                    | "Expr.str.to_integer"
                                    | "polars.ones"
                                    | "polars.zeros",
                                "dtype"
                            )
                        ),
                        "{context}"
                    );
                }
                // A list of Booleans, as a week mask is.
                (Kind::Boolean, DefaultValue::Booleans(_)) => {
                    assert_eq!(parameter.shape(), Shape::Many, "{context}");
                }
                // A held parameter's default is never read, such as `DEFAULT_QUERY_OPT_FLAGS` of
                // `optimizations`.
                (Kind::Held(_), DefaultValue::Other) => {}
                (_, DefaultValue::Other) => panic!("{context}: a default that is not read"),
                (_, DefaultValue::Required) => {
                    assert_eq!(parameter.default(), ParameterDefault::Required, "{context}");
                }
                (Kind::Boolean, value) => assert!(
                    matches!(value, DefaultValue::Boolean(_) | DefaultValue::Unset),
                    "{context}: {value:?}"
                ),
                (Kind::Choice(words), DefaultValue::String(word)) => {
                    assert!(words.contains(&word.as_str()), "{context}: {word}");
                }
                (Kind::Choice(_), value) => {
                    assert_eq!(value, &DefaultValue::Unset, "{context}");
                }
                // A starred parameter, and `**`, hold no item when not given, and a mapping that
                // Python takes as `None`, as the dtypes of `polars.struct`, is not given.
                (Kind::Pairs(..), value) => {
                    let unset = parameter.default() == ParameterDefault::Python("None");
                    assert_eq!(
                        value,
                        if unset {
                            &DefaultValue::Unset
                        } else {
                            &DefaultValue::Empty
                        },
                        "{context}"
                    );
                }
                _ => {}
            }
        }
    }
}

#[test]
fn the_catalogue_defaults_read_to_the_values_of_the_python_signatures() {
    let default = |id: &str, name: &str| {
        crate::entry(id)
            .expect("an entry")
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == name)
            .expect("a parameter")
            .default()
            .value()
    };
    // `Expr.shift(n=1, *, fill_value=None)`
    assert_eq!(default("Expr.shift", "n"), DefaultValue::Integer(1));
    assert_eq!(default("Expr.shift", "fill_value"), DefaultValue::Unset);
    // `Expr.replace(old, new=NO_DEFAULT)` and `Expr.replace_strict(old, new=NO_DEFAULT, *,
    // default=NO_DEFAULT, return_dtype=None)`: `NO_DEFAULT` is a parameter that is not given.
    assert_eq!(default("Expr.replace", "new"), DefaultValue::Unset);
    assert_eq!(
        default("Expr.replace_strict", "default"),
        DefaultValue::Unset
    );
    // `Expr.fill_null(value=None, strategy=None, limit=None)` and `Expr.is_close(other, *,
    // abs_tol=0.0, rel_tol=1e-09, nans_equal=False)`
    assert_eq!(default("Expr.fill_null", "strategy"), DefaultValue::Unset);
    assert_eq!(
        default("Expr.is_close", "abs_tol"),
        DefaultValue::Float(0.0)
    );
    assert_eq!(
        default("Expr.is_close", "rel_tol"),
        DefaultValue::Float(1e-9)
    );
    // `LazyFrame.join(other, on=None, how='inner', ..., suffix='_right', ..., coalesce=None,
    // ..., allow_parallel=True, force_parallel=False)`
    assert_eq!(default("LazyFrame.join", "other"), DefaultValue::Required);
    assert_eq!(default("LazyFrame.join", "how"), string("inner"));
    assert_eq!(default("LazyFrame.join", "suffix"), string("_right"));
    assert_eq!(default("LazyFrame.join", "coalesce"), DefaultValue::Unset);
    assert_eq!(
        default("LazyFrame.join", "allow_parallel"),
        DefaultValue::Boolean(true)
    );
    assert_eq!(
        default("LazyFrame.join", "force_parallel"),
        DefaultValue::Boolean(false)
    );
    // `LazyFrame.filter(*predicates, **constraints)`
    assert_eq!(
        default("LazyFrame.filter", "predicates"),
        DefaultValue::Empty
    );
    assert_eq!(
        default("LazyFrame.filter", "constraints"),
        DefaultValue::Empty
    );
}

#[test]
fn every_default_of_the_inventory_that_python_writes_as_a_literal_is_read() {
    let mut defaults = 0;
    for item in items() {
        for parameter in item.parameters {
            if parameter.starts_with('*') {
                continue;
            }
            let Some((name, python)) = parameter.split_once('=') else {
                continue;
            };
            defaults += 1;
            let first = python.chars().next().expect("a default is written");
            // Only a literal begins with a digit, a sign, a dot or a quote; a name, a call, a
            // tuple or a list begins with something else. What is not parsed must not be one.
            let literal = first.is_ascii_digit() || matches!(first, '-' | '+' | '.' | '\'' | '"');
            // The names that are parsed are `math.e`, as the float it is, and the two constants
            // of `scan_csv`, as their integers. `NO_DEFAULT` is parsed as unset. The one tuple
            // that is parsed is the week mask, as its Booleans.
            let literal = literal
                || matches!(
                    python,
                    "math.e" | "N_INFER_DEFAULT" | "_N_INFER_FILES_DEFAULT"
                );
            let value = read(python);
            assert_eq!(
                value == DefaultValue::Other,
                !literal
                    && !matches!(
                        python,
                        "None"
                            | "NO_DEFAULT"
                            | "True"
                            | "False"
                            | "()"
                            | "{}"
                            | "(True, True, True, True, True, False, False)"
                    ),
                "{} {name}={python}: read as {value:?}",
                item.id
            );
        }
    }
    assert!(defaults > 500, "the inventory writes {defaults} defaults");
}

#[test]
fn only_the_rows_a_method_counts_and_the_bases_of_log_and_to_integer_are_expressions_with_a_default_that_is_a_value()
 {
    // The document judges an expression to be at its default only for a parameter that counts
    // rows and has an integer for its default (`Role::Count`), which is `shift(n=1)`. The
    // base of `log` defaults to Euler's number, and an expression of that float is not judged
    // to be at it: the editor draws the base inline, where "same as the default" is not said.
    // Another expression parameter that gets a default has to be looked at there first: the first
    // bound of `int_range`, which is 0 and is the end where only one bound is given, is drawn
    // inline too.
    let mut found: Vec<(&str, &str, Role, DefaultValue)> = entries()
        .iter()
        .flat_map(|entry| {
            entry
                .parameters()
                .iter()
                .filter(|parameter| matches!(parameter.kind(), Kind::Expression(_)))
                .map(move |parameter| {
                    (
                        entry.id().as_str(),
                        parameter.name(),
                        parameter.role(),
                        parameter.default().value(),
                    )
                })
        })
        .filter(|(_, _, _, default)| {
            !matches!(
                default,
                DefaultValue::Unset | DefaultValue::Required | DefaultValue::Empty
            )
        })
        .collect();
    found.sort_by_key(|(entry, parameter, _, _)| (*entry, *parameter));
    assert_eq!(
        found,
        [
            ("Expr.arr.head", "n", Role::Count, DefaultValue::Integer(5)),
            ("Expr.arr.shift", "n", Role::Count, DefaultValue::Integer(1)),
            ("Expr.arr.tail", "n", Role::Count, DefaultValue::Integer(5)),
            ("Expr.bin.head", "n", Role::Count, DefaultValue::Integer(5)),
            ("Expr.bin.tail", "n", Role::Count, DefaultValue::Integer(5)),
            ("Expr.bottom_k", "k", Role::Count, DefaultValue::Integer(5)),
            (
                "Expr.bottom_k_by",
                "k",
                Role::Count,
                DefaultValue::Integer(5)
            ),
            ("Expr.diff", "n", Role::Count, DefaultValue::Integer(1)),
            ("Expr.head", "n", Role::Count, DefaultValue::Integer(10)),
            ("Expr.limit", "n", Role::Count, DefaultValue::Integer(10)),
            (
                "Expr.list.gather_every",
                "offset",
                Role::Count,
                DefaultValue::Integer(0)
            ),
            ("Expr.list.head", "n", Role::Count, DefaultValue::Integer(5)),
            (
                "Expr.list.shift",
                "n",
                Role::Count,
                DefaultValue::Integer(1)
            ),
            ("Expr.list.tail", "n", Role::Count, DefaultValue::Integer(5)),
            (
                "Expr.log",
                "base",
                Role::Base,
                DefaultValue::Float(std::f64::consts::E)
            ),
            (
                "Expr.pct_change",
                "n",
                Role::Count,
                DefaultValue::Integer(1)
            ),
            ("Expr.shift", "n", Role::Count, DefaultValue::Integer(1)),
            (
                "Expr.str.to_integer",
                "base",
                Role::Plain,
                DefaultValue::Integer(10)
            ),
            ("Expr.tail", "n", Role::Count, DefaultValue::Integer(10)),
            ("Expr.top_k", "k", Role::Count, DefaultValue::Integer(5)),
            ("Expr.top_k_by", "k", Role::Count, DefaultValue::Integer(5)),
            (
                "LazyFrame.shift",
                "n",
                Role::Count,
                DefaultValue::Integer(1)
            ),
            (
                "polars.int_range",
                "start",
                Role::Plain,
                DefaultValue::Integer(0)
            ),
            (
                "polars.int_ranges",
                "start",
                Role::Plain,
                DefaultValue::Integer(0)
            ),
            (
                "polars.int_ranges",
                "step",
                Role::Plain,
                DefaultValue::Integer(1)
            )
        ]
    );
}
