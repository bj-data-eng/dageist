use dageist_engine_contract::{Dtype, Rule};

use crate::allowed::ListElement::{self, Flag, Float, Null, Text, Whole};
use crate::allowed::typed_list_dtype;

fn list_of(dtype: Dtype) -> Dtype {
    Dtype::List(Box::new(dtype))
}

fn given(elements: &[ListElement], dtype: Dtype) -> Result<Dtype, Rule> {
    typed_list_dtype(elements, Some(&list_of(dtype))).map_err(|(rule, _)| rule)
}

fn typed(elements: &[ListElement]) -> Result<Dtype, Rule> {
    typed_list_dtype(elements, None).map_err(|(rule, _)| rule)
}

#[test]
fn a_list_given_no_dtype_is_typed_by_its_first_element_that_is_not_null() {
    assert_eq!(typed(&[Whole, Whole]), Ok(list_of(Dtype::Int64)));
    assert_eq!(typed(&[Null, Text]), Ok(list_of(Dtype::String)));
    assert_eq!(typed(&[Flag, Flag]), Ok(list_of(Dtype::Boolean)));
    assert_eq!(typed(&[]), Ok(list_of(Dtype::Null)));
    assert_eq!(typed(&[Null, Null]), Ok(list_of(Dtype::Null)));
}

#[test]
fn a_whole_number_or_a_flag_after_a_number_with_a_fraction_is_one_with_a_fraction() {
    assert_eq!(typed(&[Float, Whole, Flag]), Ok(list_of(Dtype::Float64)));
    assert_eq!(typed(&[Whole, Flag]), Ok(list_of(Dtype::Int64)));
}

#[test]
fn a_list_of_kinds_python_does_not_read_as_one_dtype_is_refused_by_the_rule_of_one_dtype() {
    for elements in [
        vec![Whole, Text],
        vec![Text, Whole],
        vec![Flag, Whole],
        vec![Flag, Float],
        vec![Whole, Null, Text],
        vec![Null, Float, Whole],
    ] {
        let said = typed_list_dtype(&elements, None).expect_err("refused");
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
fn a_list_given_the_dtype_of_one_value_is_refused_by_the_rule_of_a_list_dtype() {
    let said = typed_list_dtype(&[Whole], Some(&Dtype::Int64)).expect_err("refused");
    assert_eq!(said.0, Rule::TypedListIsGivenAListDtype);
    assert_eq!(
        typed_list_dtype(&[Whole], Some(&Dtype::Null)),
        Ok(Dtype::Null)
    );
}

#[test]
fn elements_of_a_kind_the_dtype_does_not_read_are_refused_whatever_the_value() {
    for (elements, dtype) in [
        (vec![Float], Dtype::Int8),
        (vec![Text], Dtype::Int64),
        (vec![Text], Dtype::Boolean),
        (vec![Whole], Dtype::String),
        (vec![Flag], Dtype::String),
        (vec![Float], Dtype::Date),
        (
            vec![Text],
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
fn elements_of_a_kind_the_dtype_reads_are_left_to_their_values() {
    for (elements, dtype) in [
        (vec![Whole, Flag, Null], Dtype::Int8),
        (vec![Whole, Float, Flag], Dtype::Float32),
        (vec![Flag], Dtype::Boolean),
        (vec![Text, Null], Dtype::String),
        (vec![Text], Dtype::Date),
        (vec![Whole, Flag], Dtype::Date),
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
fn a_text_beside_whole_numbers_or_flags_is_no_date_a_list_reads() {
    for dtype in [Dtype::Date, Dtype::Time] {
        for elements in [vec![Whole, Text], vec![Text, Flag], vec![Null, Text, Whole]] {
            assert_eq!(
                given(&elements, dtype.clone()),
                Err(Rule::TypedListElementsFitTheirDtype),
                "{elements:?} as {dtype:?}"
            );
        }
    }
}

#[test]
fn a_null_among_kinds_python_cannot_read_makes_the_widest_the_dtype_and_names_the_first_it_refuses()
{
    // Python's words for each, as its constructor of a series says them without the value.
    for (elements, said) in [
        (
            vec![Whole, Float, Null],
            "type Float64; found value of type Int64",
        ),
        (
            vec![Float, Whole, Null],
            "type Float64; found value of type Int64",
        ),
        (
            vec![Whole, Text, Null],
            "type String; found value of type Int64",
        ),
        (
            vec![Text, Float, Null],
            "type String; found value of type Float64",
        ),
        (
            vec![Flag, Text, Null],
            "type String; found value of type Boolean",
        ),
        (
            vec![Whole, Flag, Null],
            "type Int64; found value of type Boolean",
        ),
        (
            vec![Flag, Whole, Null],
            "type Int64; found value of type Boolean",
        ),
        (
            vec![Float, Flag, Null],
            "type Float64; found value of type Boolean",
        ),
    ] {
        let refused = typed_list_dtype(&elements, None).expect_err("refused");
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
        typed_list_dtype(elements, Some(&Dtype::List(Box::new(dtype))))
            .expect_err("refused")
            .1
    };
    // A number or a text dtype is refused in the words of Python's constructor of a series.
    assert_eq!(
        said(&[Float], Dtype::Int8),
        "unexpected value while building Series of type Int8; found value of type Float64"
    );
    // Python says another thing of a number with a fraction given to a moment, and of a text given
    // to a length of time it says nothing but a null, which the engine does not repeat as its own.
    assert_eq!(
        said(&[Float], Dtype::Date),
        "a number with a fraction is not read as an element of a list of Date"
    );
    let duration = Dtype::Duration(dageist_engine_contract::TimeUnit::Microseconds);
    assert_eq!(
        said(&[Float], duration.clone()),
        "a number with a fraction is not read as an element of a list of Duration(us)"
    );
    assert_eq!(
        said(&[Text], duration),
        "a text given to a length of time is read by Python as a null, which the engine refuses"
    );
    // A mix of texts and numbers given to a moment is the engine's words too, naming the first
    // element that is not of the kind of the first.
    assert_eq!(
        said(&[Whole, Text], Dtype::Time),
        "a text is not read as an element of a list of Time"
    );
    assert_eq!(
        said(&[Text, Whole], Dtype::Date),
        "a whole number is not read as an element of a list of Date"
    );
    assert_eq!(
        said(&[Null, Text, Flag], Dtype::Date),
        "a flag is not read as an element of a list of Date"
    );
}
