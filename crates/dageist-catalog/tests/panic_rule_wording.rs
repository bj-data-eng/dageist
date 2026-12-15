//! The recorded list and array refusals use only catalogue eligibility and neutral dtypes.

use dageist_catalog::allowed::forbids_receiver;
use dageist_engine_contract::{Dtype, Rule};

#[test]
fn an_unimplemented_array_element_names_the_element_and_operation() {
    let dtype = Dtype::Array(Box::new(Dtype::String), 2);
    for (entry, expected) in [
        (
            "Expr.arr.min",
            "`arr.min` of an `Array` of `String`",
        ),
        (
            "Expr.arr.max",
            "`arr.max` of an `Array` of `String`",
        ),
        (
            "Expr.reverse",
            "`reverse` of an `Array` of `String`",
        ),
    ] {
        let (rule, reason) = forbids_receiver(entry, &dtype).expect("the element is refused");
        assert_eq!(rule, Rule::ElementDtypeIsImplemented);
        assert_eq!(reason, expected);
    }
}

#[test]
fn a_mean_of_float16_list_elements_names_the_element() {
    let dtype = Dtype::List(Box::new(Dtype::Float16));
    let (rule, reason) =
        forbids_receiver("Expr.list.mean", &dtype).expect("the element is refused");
    assert_eq!(rule, Rule::ElementDtypeIsImplemented);
    assert_eq!(
        reason,
        "`list.mean` of a `List` of `Float16`"
    );
}
