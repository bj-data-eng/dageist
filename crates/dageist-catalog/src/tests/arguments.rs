use crate::{
    ArgumentErrorKind, ArgumentPart, ArgumentValue, ArgumentView, entry, validate_arguments,
};

enum Argument {
    Expression,
    Columns,
    Integer,
    Float,
    String,
    Boolean,
    Choice(String),
    Dtype,
    Many(Vec<Self>),
    Pairs(Vec<(Self, Self)>),
}

impl ArgumentValue for Argument {
    fn view(&self) -> ArgumentView<'_, Self> {
        match self {
            Self::Expression => ArgumentView::Expression,
            Self::Columns => ArgumentView::Columns,
            Self::Integer => ArgumentView::Integer,
            Self::Float => ArgumentView::Float,
            Self::String => ArgumentView::String,
            Self::Boolean => ArgumentView::Boolean,
            Self::Choice(word) => ArgumentView::Choice(word),
            Self::Dtype => ArgumentView::Dtype,
            Self::Many(items) => ArgumentView::Many(items),
            Self::Pairs(pairs) => ArgumentView::Pairs(pairs),
        }
    }
}

fn given(id: &str, arguments: Vec<(&str, Argument)>) -> Result<(), ArgumentErrorKind> {
    validate_arguments(entry(id).expect("an entry"), &arguments).map_err(|error| error.into_kind())
}

fn choice(word: &str) -> Argument {
    Argument::Choice(word.to_owned())
}

#[test]
fn a_name_that_is_not_a_parameter_of_the_entry_is_refused() {
    // `Expr.shift(n=1, *, fill_value=None)` has no `periods`, and `eq`'s `other` is not
    // a parameter of `shift`.
    for name in ["periods", "other", "", "N"] {
        let error =
            given("Expr.shift", vec![(name, Argument::Integer)]).expect_err("an unknown parameter");
        assert!(
            matches!(&error, ArgumentErrorKind::UnknownParameter(parameter) if parameter == name),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn a_parameter_given_twice_is_refused() {
    let error = given(
        "Expr.shift",
        vec![("n", Argument::Expression), ("n", Argument::Expression)],
    )
    .expect_err("a repeated parameter");
    assert!(
        matches!(error, ArgumentErrorKind::Repeated { parameter: "n" }),
        "{error:?}"
    );
}

#[test]
fn an_argument_of_another_kind_than_its_parameter_is_refused_with_both_named() {
    // Each case: entry, parameter, argument, what the parameter takes, what was given.
    let cases: Vec<(&str, &str, Argument, &str, &str)> = vec![
        (
            "Expr.eq",
            "other",
            Argument::Integer,
            "an expression",
            "an integer",
        ),
        (
            "Expr.first",
            "ignore_nulls",
            Argument::String,
            "a Boolean",
            "a string",
        ),
        (
            "LazyFrame.join",
            "other",
            Argument::Expression,
            "a table",
            "an expression",
        ),
        (
            "LazyFrame.join",
            "suffix",
            Argument::Integer,
            "a string",
            "an integer",
        ),
        (
            "polars.col",
            "name",
            Argument::String,
            "column names",
            "a string",
        ),
        (
            "polars.lit",
            "dtype",
            Argument::String,
            "a dtype",
            "a string",
        ),
        (
            "polars.lit",
            "value",
            Argument::Columns,
            "an integer, float, string or Boolean literal, or a list literal of them",
            "column names",
        ),
        (
            "Expr.dt.total_days",
            "fractional",
            Argument::Choice("true".to_owned()),
            "a Boolean",
            "one of the parameter's options",
        ),
        (
            "LazyFrame.join",
            "how",
            Argument::String,
            "one of the parameter's options",
            "a string",
        ),
    ];
    for (id, parameter, argument, expected, found) in cases {
        let error =
            given(id, vec![(parameter, argument)]).expect_err("an argument of another kind");
        assert!(
            matches!(
                &error,
                ArgumentErrorKind::WrongKind { parameter: named, expected: wanted, found: got }
                    if *named == parameter && *wanted == expected && *got == found
            ),
            "{id} {parameter}: {error:?}"
        );
    }
}

#[test]
fn a_parameter_of_shape_many_takes_a_list_and_each_item_must_fit() {
    // `LazyFrame.sort(by, *more_by, ...)`: `by` and `more_by` are lists of expressions.
    for parameter in ["by", "more_by"] {
        let error = given("LazyFrame.sort", vec![(parameter, Argument::Expression)])
            .expect_err("one expression is not a list");
        assert!(
            matches!(
                &error,
                ArgumentErrorKind::WrongKind { parameter: named, expected: "a list", found: "an expression" }
                    if *named == parameter
            ),
            "{parameter}: {error:?}"
        );
        let error = given(
            "LazyFrame.sort",
            vec![(parameter, Argument::Many(vec![Argument::Boolean]))],
        )
        .expect_err("a Boolean is not an expression");
        assert!(
            matches!(
                &error,
                ArgumentErrorKind::WrongKind {
                    expected: "an expression",
                    found: "a Boolean",
                    ..
                }
            ),
            "{parameter}: {error:?}"
        );
        assert!(
            given(
                "LazyFrame.sort",
                vec![(parameter, Argument::Many(Vec::new()))]
            )
            .is_ok()
        );
    }
    // A list of lists is no list of expressions.
    let nested = Argument::Many(vec![Argument::Many(vec![Argument::Expression])]);
    assert!(given("LazyFrame.sort", vec![("by", nested)]).is_err());
}

#[test]
fn a_parameter_of_shape_one_does_not_take_a_list() {
    let error = given(
        "Expr.eq",
        vec![("other", Argument::Many(vec![Argument::Expression]))],
    )
    .expect_err("a list is not one expression");
    assert!(
        matches!(
            error,
            ArgumentErrorKind::WrongKind {
                parameter: "other",
                expected: "an expression",
                found: "a list"
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_parameter_per_item_takes_one_argument_or_a_list_of_them() {
    // `LazyFrame.sort(..., descending=False, ...)`: one Boolean, or one for each key.
    assert!(given("LazyFrame.sort", vec![("descending", Argument::Boolean)]).is_ok());
    assert!(
        given(
            "LazyFrame.sort",
            vec![(
                "descending",
                Argument::Many(vec![Argument::Boolean, Argument::Boolean])
            )]
        )
        .is_ok()
    );
    let error = given("LazyFrame.sort", vec![("descending", Argument::Integer)])
        .expect_err("an integer is not a Boolean");
    assert!(
        matches!(
            error,
            ArgumentErrorKind::WrongKind {
                parameter: "descending",
                expected: "a Boolean",
                found: "an integer"
            }
        ),
        "{error:?}"
    );
    let error = given(
        "LazyFrame.sort",
        vec![(
            "descending",
            Argument::Many(vec![Argument::Boolean, Argument::String]),
        )],
    )
    .expect_err("an item that is not a Boolean");
    assert!(
        matches!(
            error,
            ArgumentErrorKind::WrongKind {
                found: "a string",
                ..
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_word_that_is_not_one_of_the_choices_is_refused_before_building() {
    let error =
        given("LazyFrame.join", vec![("how", choice("outer"))]).expect_err("an unknown word");
    assert!(
        matches!(&error, ArgumentErrorKind::UnknownChoice { parameter: "how", word } if word == "outer"),
        "{error:?}"
    );
    assert!(given("LazyFrame.join", vec![("how", choice("cross"))]).is_ok());
}

#[test]
fn pairs_are_checked_on_each_side() {
    // `LazyFrame.rename(mapping)`: a column name to a new name, which is a string.
    let ok = Argument::Pairs(vec![(Argument::Columns, Argument::String)]);
    assert!(given("LazyFrame.rename", vec![("mapping", ok)]).is_ok());
    let value = Argument::Pairs(vec![(Argument::Columns, Argument::Expression)]);
    let error = given("LazyFrame.rename", vec![("mapping", value)])
        .expect_err("an expression is not a column name");
    assert!(
        matches!(
            error,
            ArgumentErrorKind::WrongKind {
                parameter: "mapping",
                expected: "a string",
                found: "an expression"
            }
        ),
        "{error:?}"
    );
    let key = Argument::Pairs(vec![(Argument::String, Argument::String)]);
    assert!(given("LazyFrame.rename", vec![("mapping", key)]).is_err());
    // `LazyFrame.with_columns(**named_exprs)`: a column name to an expression.
    let named = Argument::Pairs(vec![(Argument::Columns, Argument::Expression)]);
    assert!(given("LazyFrame.with_columns", vec![("named_exprs", named)]).is_ok());
    // A list of names is not pairs.
    let not_pairs = Argument::Many(vec![Argument::Columns]);
    assert!(given("LazyFrame.with_columns", vec![("named_exprs", not_pairs)]).is_err());
}

/// `LazyFrame.cast(dtypes, *, strict=True)` takes a dict of dtypes by column or one dtype for every
/// column: pairs of a column and a dtype, or a dtype, and nothing else.
#[test]
fn a_cast_takes_pairs_of_a_column_and_a_dtype_or_one_dtype() {
    let pairs = Argument::Pairs(vec![(Argument::Columns, Argument::Dtype)]);
    assert!(given("LazyFrame.cast", vec![("dtypes", pairs)]).is_ok());
    assert!(
        given(
            "LazyFrame.cast",
            vec![("dtypes", Argument::Pairs(Vec::new()))]
        )
        .is_ok()
    );
    assert!(given("LazyFrame.cast", vec![("dtypes", Argument::Dtype)]).is_ok());
    assert!(
        given(
            "LazyFrame.cast",
            vec![("dtypes", Argument::Dtype), ("strict", Argument::Boolean)]
        )
        .is_ok()
    );
    // The dtype side of a pair is a dtype, and the other is a column, each refused at its own part.
    let pairs = Argument::Pairs(vec![(Argument::Columns, Argument::String)]);
    let error = given("LazyFrame.cast", vec![("dtypes", pairs)]).expect_err("a string is no dtype");
    assert!(
        matches!(
            error,
            ArgumentErrorKind::WrongKind {
                parameter: "dtypes",
                expected: "a dtype",
                ..
            }
        ),
        "{error:?}"
    );
    let key = Argument::Pairs(vec![(Argument::Dtype, Argument::Dtype)]);
    assert!(given("LazyFrame.cast", vec![("dtypes", key)]).is_err());
    // Neither a list nor a string is pairs or a dtype.
    assert!(
        given(
            "LazyFrame.cast",
            vec![("dtypes", Argument::Many(vec![Argument::Dtype]))]
        )
        .is_err()
    );
    assert!(given("LazyFrame.cast", vec![("dtypes", Argument::String)]).is_err());
}

#[test]
fn lit_takes_a_value_of_any_type_a_step_can_type() {
    for value in [
        Argument::Integer,
        Argument::Float,
        Argument::String,
        Argument::Boolean,
        Argument::Boolean,
    ] {
        assert!(given("polars.lit", vec![("value", value)]).is_ok());
    }
    let with_dtype = vec![("value", Argument::Integer), ("dtype", Argument::Dtype)];
    assert!(given("polars.lit", with_dtype).is_ok());
    // A list literal, empty, of values or of a null, is a value of a list; a list in a list, a
    // list of names and a list of expressions are not.
    for items in [
        vec![],
        vec![Argument::Integer, Argument::Float],
        vec![Argument::String, Argument::Boolean],
    ] {
        assert!(given("polars.lit", vec![("value", Argument::Many(items))]).is_ok());
    }
    for items in [
        vec![Argument::Many(vec![Argument::Integer])],
        vec![Argument::Columns],
        vec![Argument::Expression],
    ] {
        assert!(given("polars.lit", vec![("value", Argument::Many(items))]).is_err());
    }
}

#[test]
fn structural_faults_keep_the_document_item_and_pair_paths() {
    let sort = entry("LazyFrame.sort").unwrap();
    let error = validate_arguments(
        sort,
        &[(
            "by",
            Argument::Many(vec![Argument::Expression, Argument::String]),
        )],
    )
    .unwrap_err();
    assert_eq!(error.parameter(), "by");
    assert_eq!(
        error.parts().copied().collect::<Vec<_>>(),
        [ArgumentPart::Item(1)]
    );

    let rename = entry("LazyFrame.rename").unwrap();
    let error = validate_arguments(
        rename,
        &[(
            "mapping",
            Argument::Pairs(vec![(Argument::Columns, Argument::Expression)]),
        )],
    )
    .unwrap_err();
    assert_eq!(error.parameter(), "mapping");
    assert_eq!(
        error.parts().copied().collect::<Vec<_>>(),
        [ArgumentPart::Value(0)]
    );
}

#[test]
fn a_later_wrong_kind_takes_precedence_over_duplicate_names() {
    let sort = entry("LazyFrame.sort").unwrap();
    let error = validate_arguments(
        sort,
        &[
            ("descending", Argument::Boolean),
            ("descending", Argument::String),
        ],
    )
    .unwrap_err();
    assert_eq!(error.parameter(), "descending");
    assert_eq!(error.parts().next(), None);
    assert!(matches!(
        error.into_kind(),
        ArgumentErrorKind::WrongKind {
            parameter: "descending",
            expected: "a Boolean",
            found: "a string"
        }
    ));
}

#[test]
fn the_indices_of_a_gather_are_an_expression_or_a_list_of_integers() {
    assert_eq!(
        given("LazyFrame.gather", vec![("indices", Argument::Expression)]),
        Ok(())
    );
    assert_eq!(
        given(
            "LazyFrame.gather",
            vec![(
                "indices",
                Argument::Many(vec![Argument::Integer, Argument::Integer])
            )]
        ),
        Ok(())
    );
    // A list of anything but integers is refused where it stands, as is a list of lists.
    for item in [Argument::Float, Argument::String, Argument::Boolean] {
        let error = given(
            "LazyFrame.gather",
            vec![("indices", Argument::Many(vec![Argument::Integer, item]))],
        )
        .expect_err("not an integer");
        assert!(
            matches!(
                error,
                ArgumentErrorKind::WrongKind {
                    parameter: "indices",
                    ..
                }
            ),
            "{error:?}"
        );
    }
    let nested = given(
        "LazyFrame.gather",
        vec![(
            "indices",
            Argument::Many(vec![Argument::Many(vec![Argument::Integer])]),
        )],
    );
    assert!(nested.is_err(), "{nested:?}");
}
