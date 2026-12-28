use dageist_engine_contract::{Categories, Dtype, EnumCategories, Rule};

use crate::allowed::ListElement::{self, Boolean, Float, Integer, Null, String};
use crate::allowed::list_literal_dtype;

fn list_of(dtype: Dtype) -> Dtype {
    Dtype::List(Box::new(dtype))
}

fn given(elements: &[ListElement], dtype: Dtype) -> Result<Dtype, Rule> {
    list_literal_dtype(elements, Some(&list_of(dtype))).map_err(|(rule, _)| rule)
}

fn inferred_dtype(elements: &[ListElement]) -> Result<Dtype, Rule> {
    list_literal_dtype(elements, None).map_err(|(rule, _)| rule)
}

#[test]
fn a_list_given_no_dtype_has_the_dtype_of_its_first_element_that_is_not_null() {
    assert_eq!(
        inferred_dtype(&[Integer, Integer]),
        Ok(list_of(Dtype::Int64))
    );
    assert_eq!(inferred_dtype(&[Null, String]), Ok(list_of(Dtype::String)));
    assert_eq!(
        inferred_dtype(&[Boolean, Boolean]),
        Ok(list_of(Dtype::Boolean))
    );
    assert_eq!(inferred_dtype(&[]), Ok(list_of(Dtype::Null)));
    assert_eq!(inferred_dtype(&[Null, Null]), Ok(list_of(Dtype::Null)));
}

#[test]
fn an_integer_or_a_boolean_after_a_float_is_a_float() {
    assert_eq!(
        inferred_dtype(&[Float, Integer, Boolean]),
        Ok(list_of(Dtype::Float64))
    );
    assert_eq!(
        inferred_dtype(&[Integer, Boolean]),
        Ok(list_of(Dtype::Int64))
    );
}

#[test]
fn a_list_of_types_python_does_not_infer_as_one_dtype_is_refused_by_the_rule_of_one_dtype() {
    for elements in [
        vec![Integer, String],
        vec![String, Integer],
        vec![Boolean, Integer],
        vec![Boolean, Float],
        vec![Integer, Null, String],
        vec![Null, Float, Integer],
    ] {
        let said = list_literal_dtype(&elements, None).expect_err("refused");
        assert_eq!(said.0, Rule::TypedListMeetsOneDtype, "{elements:?}");
        assert!(
            said.1
                .starts_with("unexpected value while building Series of type"),
            "{}",
            said.1
        );
    }
}

#[test]
fn a_list_given_the_dtype_of_a_scalar_is_refused_by_the_rule_of_a_list_dtype() {
    let said = list_literal_dtype(&[Integer], Some(&Dtype::Int64)).expect_err("refused");
    assert_eq!(said.0, Rule::TypedListIsGivenAListDtype);
    assert_eq!(
        list_literal_dtype(&[Integer], Some(&Dtype::Null)),
        Ok(Dtype::Null)
    );
}

#[test]
fn elements_of_a_type_the_dtype_does_not_take_are_refused_whatever_the_value() {
    for (elements, dtype) in [
        (vec![Float], Dtype::Int8),
        (vec![String], Dtype::Int64),
        (vec![String], Dtype::Boolean),
        (vec![Integer], Dtype::String),
        (vec![Boolean], Dtype::String),
        (vec![Float], Dtype::Date),
        (
            vec![String],
            Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds),
        ),
    ] {
        assert_eq!(
            given(&elements, dtype.clone()),
            Err(Rule::TypedListElementsFitTheirDtype),
            "{elements:?} as {dtype:?}"
        );
    }
}

#[test]
fn elements_of_a_type_the_dtype_takes_are_left_to_their_values() {
    for (elements, dtype) in [
        (vec![Integer, Boolean, Null], Dtype::Int8),
        (vec![Integer, Float, Boolean], Dtype::Float32),
        (vec![Boolean], Dtype::Boolean),
        (vec![String, Null], Dtype::String),
        (vec![String], Dtype::Date),
        (vec![Integer, Boolean], Dtype::Date),
        (vec![Null, Null], Dtype::Time),
    ] {
        assert_eq!(
            given(&elements, dtype.clone()),
            Ok(list_of(dtype.clone())),
            "{elements:?} as {dtype:?}"
        );
    }
}

#[test]
fn a_string_beside_integers_or_booleans_is_no_date_a_list_parses() {
    for dtype in [Dtype::Date, Dtype::Time] {
        for elements in [
            vec![Integer, String],
            vec![String, Boolean],
            vec![Null, String, Integer],
        ] {
            assert_eq!(
                given(&elements, dtype.clone()),
                Err(Rule::TypedListElementsFitTheirDtype),
                "{elements:?} as {dtype:?}"
            );
        }
    }
}

#[test]
fn a_null_among_types_python_cannot_infer_makes_the_widest_the_dtype_and_names_the_first_refused() {
    // Python's words for each, as its constructor of a series says them without the value.
    for (elements, said) in [
        (
            vec![Integer, Float, Null],
            "type Float64; found value of type Int64",
        ),
        (
            vec![Float, Integer, Null],
            "type Float64; found value of type Int64",
        ),
        (
            vec![Integer, String, Null],
            "type String; found value of type Int64",
        ),
        (
            vec![String, Float, Null],
            "type String; found value of type Float64",
        ),
        (
            vec![Boolean, String, Null],
            "type String; found value of type Boolean",
        ),
        (
            vec![Integer, Boolean, Null],
            "type Int64; found value of type Boolean",
        ),
        (
            vec![Boolean, Integer, Null],
            "type Int64; found value of type Boolean",
        ),
        (
            vec![Float, Boolean, Null],
            "type Float64; found value of type Boolean",
        ),
    ] {
        let refused = list_literal_dtype(&elements, None).expect_err("refused");
        assert_eq!(
            refused.1,
            format!("unexpected value while building Series of {said}"),
            "{elements:?}"
        );
    }
}

#[test]
fn the_words_of_an_element_no_dtype_reads_are_pythons_only_where_python_says_them() {
    let said = |elements: &[ListElement], dtype: Dtype| {
        list_literal_dtype(elements, Some(&Dtype::List(Box::new(dtype))))
            .expect_err("refused")
            .1
    };
    // A numeric or a string dtype is refused in the words of Python's constructor of a series.
    assert_eq!(
        said(&[Float], Dtype::Int8),
        "unexpected value while building Series of type Int8; found value of type Float64"
    );
    // Python says another thing of a float given to a `Datetime`, and of a string given to a
    // `Duration` it says only a null, which the engine does not repeat as its own.
    assert_eq!(
        said(&[Float], Dtype::Date),
        "a float given as an element of `List(Date)`"
    );
    let duration = Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds);
    assert_eq!(
        said(&[Float], duration.clone()),
        "a float given as an element of `List(Duration(us))`"
    );
    assert_eq!(
        said(&[String], duration),
        "a string given as an element of `List(Duration)`"
    );
    // A mix of strings and numeric values given to a `Datetime` is the engine's words too, naming
    // the first element that is not of the dtype of the first.
    assert_eq!(
        said(&[Integer, String], Dtype::Time),
        "a string given as an element of `List(Time)`"
    );
    assert_eq!(
        said(&[String, Integer], Dtype::Date),
        "an integer given as an element of `List(Date)`"
    );
    assert_eq!(
        said(&[Null, String, Boolean], Dtype::Date),
        "a Boolean given as an element of `List(Date)`"
    );
}

#[test]
fn a_string_is_an_element_of_a_list_of_a_categorical_or_an_enum() {
    for dtype in [
        Dtype::Categorical(Categories::global()),
        Dtype::Enum(EnumCategories::listed_of(vec!["a".to_owned()])),
    ] {
        assert_eq!(
            given(&[String, Null], dtype.clone()),
            Ok(list_of(dtype.clone()))
        );
        assert_eq!(
            given(&[Integer], dtype),
            Err(Rule::TypedListElementsFitTheirDtype)
        );
    }
}
