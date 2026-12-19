use dageist_engine_contract::{Call, DocumentDtype, NamedArgument, Rule, TimeZonePolicy, Value};

use crate::allowed::{ReinterpretGiven, forbids_reinterpret_given};
use crate::call::reinterpret_given_refused;
use crate::entry;

/// Python refuses a call that gives neither `signed` nor a `dtype`, and one that gives both, with
/// its own words, and takes each of the two alone.
#[test]
fn reinterpret_given_neither_or_both_is_refused_with_pythons_words() {
    let words = "reinterpret requires exactly one of `signed` or `dtype` to be specified";
    let rule = Rule::ReinterpretTakesSignedOrADtype;
    for (signed, dtype, refused) in [
        (false, false, true),
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ] {
        let found = forbids_reinterpret_given(ReinterpretGiven { signed, dtype });
        assert_eq!(
            found,
            refused.then(|| (rule, words.to_owned())),
            "signed {signed}, dtype {dtype}"
        );
    }
}

fn dtype(word: &str) -> Value {
    Value::Dtype(DocumentDtype::parse(word, TimeZonePolicy::Validate).expect("a dtype"))
}

/// A call given neither is refused at the call, which has no parameter to put the refusal at, and a
/// call given both at the `dtype`; a `signed` written as `None` is not given, so it is refused with
/// no argument beside it and taken beside a dtype, and a dtype is given whether the tables have a
/// class of it or not.
#[test]
fn reinterpret_is_refused_at_the_call_for_neither_and_at_the_dtype_for_both() {
    let refused = |arguments: Vec<NamedArgument>| {
        let call = Call::from_parts("Expr.reinterpret", arguments);
        reinterpret_given_refused(&call, entry("Expr.reinterpret").expect("an entry"))
            .map(|found| (found.0, found.1))
    };
    let signed = |value: Value| NamedArgument::new("signed", value);
    let dtype = |word: &str| NamedArgument::new("dtype", dtype(word));
    let at_the_call = Some((None, Rule::ReinterpretTakesSignedOrADtype));
    let at_the_dtype = Some((Some("dtype"), Rule::ReinterpretTakesSignedOrADtype));
    assert_eq!(refused(vec![]), at_the_call);
    assert_eq!(refused(vec![signed(Value::Boolean(None))]), at_the_call);
    assert_eq!(refused(vec![signed(Value::Boolean(Some(true)))]), None);
    assert_eq!(refused(vec![signed(Value::Boolean(Some(false)))]), None);
    assert_eq!(refused(vec![dtype("UInt64")]), None);
    assert_eq!(
        refused(vec![signed(Value::Boolean(None)), dtype("UInt64")]),
        None
    );
    assert_eq!(
        refused(vec![signed(Value::Boolean(Some(true))), dtype("UInt64")]),
        at_the_dtype
    );
    assert_eq!(
        refused(vec![
            signed(Value::Boolean(Some(false))),
            dtype("List(Int64)")
        ]),
        at_the_dtype
    );
    // A dtype the tables have no class of is given all the same.
    assert_eq!(refused(vec![dtype("List(List(Int64))")]), None);
    assert_eq!(
        refused(vec![
            signed(Value::Boolean(Some(true))),
            dtype("List(List(Int64))")
        ]),
        at_the_dtype
    );
}

/// Only `reinterpret` is asked.
#[test]
fn no_other_entry_is_refused_for_what_reinterpret_is() {
    let call = Call::from_parts("Expr.shift", vec![]);
    assert_eq!(
        reinterpret_given_refused(&call, entry("Expr.shift").expect("an entry")),
        None
    );
}
