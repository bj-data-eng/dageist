//! Candidates for a `Slot` against Polars' documented behavior: the dtype a
//! literal has is the one Polars gives it, and a candidate fits where the
//! tables allow its dtype.

use super::local::{default_argument, fit};

use crate::allowed::{
    After, ArgumentSlot, Candidate, InsertionPoint, Literal, Slot, option_offers,
};
use dageist_catalog::allowed::{Context, Outer, Representative, ResultLength};
use dageist_engine_contract::RefusalSource;
use dageist_engine_contract::Rule;

fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
}

fn after(dtype: Representative) -> After {
    After::Value {
        dtype,
        result_length: ResultLength::FrameLength,
    }
}

fn select() -> Context {
    Context::step(Outer::Select)
}

/// The `Slot` of the argument `parameter` of `id` after a value of `receiver`, in a select.
fn argument(id: &str, parameter: &'static str, receiver: Representative) -> Slot<'static> {
    let insertion_point = InsertionPoint::new(select(), after(receiver));
    Slot::new(
        None,
        Some(ArgumentSlot::new(entry(id), parameter, insertion_point)),
    )
    .expect("a slot")
}

#[test]
fn a_literal_fits_where_the_dtype_polars_gives_it_does() {
    // `dt.offset_by` takes a duration written as a string: a numeric literal is no duration.
    let by = argument("Expr.dt.offset_by", "by", Representative::Datetime);
    let string = fit(&Candidate::Literal(Literal::String("1d".to_owned())), &by).expect("a class");
    assert_eq!(string.dtype(), Representative::String);
    assert!(string.verdict().is_allowed(), "{string:?}");
    for literal in [Literal::Integer(1), Literal::Float(1.5)] {
        let found = fit(&Candidate::Literal(literal.clone()), &by).expect("a class");
        let refusal = found
            .verdict()
            .refusal()
            .expect("a numeric literal is no duration");
        assert!(
            matches!(refusal.source(), RefusalSource::Polars(_)),
            "{literal:?}: {refusal:?}"
        );
    }
    // `sub` takes a numeric literal after a float: 1.5 is a Float64, and a string is not numeric.
    let other = argument("Expr.sub", "other", Representative::Float64);
    let float = fit(&Candidate::Literal(Literal::Float(1.5)), &other).expect("a class");
    assert_eq!(float.dtype(), Representative::Float64);
    assert!(float.verdict().is_allowed(), "{float:?}");
    assert!(
        !fit(&Candidate::Literal(Literal::String("x".to_owned())), &other)
            .expect("a class")
            .verdict()
            .is_allowed()
    );
}

#[test]
fn a_column_and_an_input_fit_by_the_class_of_their_dtype() {
    let by = argument("Expr.dt.offset_by", "by", Representative::Datetime);
    let input = |dtype| Candidate::Input {
        dtype,
        result_length: ResultLength::Scalar,
    };
    for (candidate, fits) in [
        (Candidate::Column(Representative::String), true),
        (Candidate::Column(Representative::Int64), false),
        (input(Representative::String), true),
        (input(Representative::Int8), false),
    ] {
        let found = fit(&candidate, &by).expect("a class");
        assert_eq!(found.verdict().is_allowed(), fits, "{candidate:?}");
    }
}

#[test]
fn a_candidate_at_the_root_is_judged_by_the_context_it_is_in() {
    let filter = Slot::new(Some(Context::step(Outer::Filter)), None).expect("a slot");
    // A column is offered as the root of a predicate, and may end it only if it is a Boolean.
    let integer = fit(&Candidate::Column(Representative::Int64), &filter).expect("a class");
    let allowance = integer.verdict().allowance().expect("it may stand");
    let refusal = allowance
        .can_end()
        .refusal()
        .expect("it may not end a predicate");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    let boolean = fit(&Candidate::Column(Representative::Boolean), &filter).expect("a class");
    assert!(
        boolean
            .verdict()
            .allowance()
            .expect("it may stand")
            .can_end()
            .is_allowed()
    );
    // A connected value is a literal of its dtype, and a list is a count of values of its own: the
    // values of another table, which are not this table's rows.
    let value = Candidate::Input {
        dtype: Representative::Boolean,
        result_length: ResultLength::Scalar,
    };
    let list = Candidate::Input {
        dtype: Representative::Boolean,
        result_length: ResultLength::Counted,
    };
    let result_lengths = [value, list].map(|candidate| {
        fit(&candidate, &filter)
            .expect("a class")
            .verdict()
            .allowance()
            .expect("it may stand")
            .result_length()
    });
    assert_eq!(
        result_lengths,
        [ResultLength::Scalar, ResultLength::Counted]
    );
}

#[test]
fn a_candidate_that_stands_and_is_an_argument_must_fit_both() {
    // `over`'s `partition_by` is an argument of `over` and an expression in a
    // context of its own. A key may be a column of any dtype there.
    let insertion_point = InsertionPoint::new(select(), after(Representative::Int64));
    let key = Slot::new(
        Some(Context::inside(
            Outer::Select,
            dageist_catalog::allowed::Nested::PartitionBy,
        )),
        Some(ArgumentSlot::new(
            entry("Expr.over"),
            "partition_by",
            insertion_point,
        )),
    )
    .expect("a slot");
    let found = fit(&Candidate::Column(Representative::String), &key).expect("a class");
    assert!(found.verdict().is_allowed(), "{found:?}");
}

#[test]
fn a_candidate_with_no_class_cannot_be_judged_and_a_slot_needs_a_context_or_an_argument() {
    let rows = argument("Expr.shift", "n", Representative::Int64);
    assert_eq!(
        fit(&Candidate::Literal(Literal::Float(f64::NAN)), &rows).map(|found| found.dtype()),
        Some(Representative::Float64)
    );
    assert!(Slot::new(None, None).is_none());
    assert_eq!(
        Representative::of_name("Datetime(ns)"),
        Some(Representative::Datetime)
    );
    assert_eq!(Representative::of_name("Categorical"), None);
}

#[test]
fn a_method_is_added_with_polars_default_when_the_tables_allow_it() {
    let insertion_point = InsertionPoint::new(select(), after(Representative::Int64));
    // `shift(n=1)`: one row, an integer.
    let shift = default_argument(entry("Expr.shift"), &insertion_point).expect("a default");
    assert_eq!(shift.parameter(), "n");
    assert_eq!(shift.literal(), &Literal::Integer(1));
    // `is_null` takes no argument, and `dt.offset_by` has no default.
    assert_eq!(
        default_argument(entry("Expr.is_null"), &insertion_point),
        None
    );
    assert_eq!(
        default_argument(entry("Expr.dt.offset_by"), &insertion_point),
        None
    );
}

#[test]
fn the_options_of_an_entry_come_with_their_default_and_the_words_it_may_be_set_to() {
    let over = option_offers(entry("Expr.over"), &[]);
    let names: Vec<&str> = over.iter().map(|option| option.parameter()).collect();
    assert_eq!(names, ["descending", "nulls_last", "mapping_strategy"]);
    let boolean = &over[0];
    assert_eq!(boolean.default_word(), Some("false"));
    let words = |option: &crate::allowed::OptionOffer| -> Vec<String> {
        option
            .words()
            .iter()
            .map(|word| word.word().to_owned())
            .collect()
    };
    assert_eq!(words(boolean), ["true", "false"]);
    let strategy = &over[2];
    assert_eq!(strategy.default_word(), Some("group_to_rows"));
    assert_eq!(words(strategy), ["group_to_rows", "join", "explode"]);
    // Each is allowed set alone.
    assert!(
        over.iter()
            .flat_map(|option| option.words())
            .all(|word| word.refusal().is_none())
    );
    // An entry with no Boolean or choice parameter has no option.
    assert!(option_offers(entry("Expr.is_null"), &[]).is_empty());
}

#[test]
fn a_list_of_booleans_has_no_word_and_is_not_among_the_options() {
    // `week_mask` holds a Boolean for each day of the week, so no one word sets it.
    for id in [
        "Expr.dt.add_business_days",
        "Expr.dt.is_business_day",
        "polars.business_day_count",
    ] {
        let offers = option_offers(entry(id), &[]);
        assert!(
            offers.iter().all(|offer| offer.parameter() != "week_mask"),
            "{id}: {offers:?}"
        );
    }
}

#[test]
fn a_boolean_without_effect_on_a_pattern_literal_is_in_the_signature_and_is_not_offered() {
    use dageist_catalog::Kind;
    let parameter_names = |id: &str| -> Vec<&'static str> {
        entry(id)
            .parameters()
            .iter()
            .filter(|parameter| parameter.kind() == Kind::Boolean)
            .map(|parameter| parameter.name())
            .collect()
    };
    let offered = |id: &str| -> Vec<&'static str> {
        option_offers(entry(id), &[])
            .iter()
            .map(|option| option.parameter())
            .collect()
    };
    // Python takes `strict` of `contains` and `find`, and a pattern literal that is no regular
    // expression is refused whatever it says, so the engine says nothing of what it may be set to.
    for id in ["Expr.str.contains", "Expr.str.find"] {
        assert_eq!(parameter_names(id), ["literal", "strict"], "{id}");
        assert_eq!(offered(id), ["literal"], "{id}");
    }
    // A split's separator may be a column of patterns, which `strict` decides for.
    assert_eq!(
        offered("Expr.str.split"),
        ["inclusive", "literal", "strict"]
    );
}

#[test]
fn a_word_is_refused_for_the_reason_polars_gives_beside_the_options_already_chosen() {
    // A join that takes no keys, a cross join, is refused with any validation; an anti join
    // is refused only the validations that count matches on both sides.
    let validate = |how: &str| {
        let offers = option_offers(entry("LazyFrame.join"), &[("how", how)]);
        let option = offers
            .into_iter()
            .find(|option| option.parameter() == "validate")
            .expect("validate");
        option
            .words()
            .iter()
            .map(|word| (word.word().to_owned(), word.refusal().map(|r| r.source())))
            .collect::<Vec<_>>()
    };
    let refused: Vec<String> = validate("anti")
        .into_iter()
        .filter(|(_, source)| source.is_some())
        .map(|(word, _)| word)
        .collect();
    let mut refused = refused;
    refused.sort();
    assert_eq!(refused, ["1:1", "1:m", "m:1"]);
    let cross = validate("cross");
    assert!(
        cross
            .iter()
            .all(|(_, source)| matches!(source, Some(RefusalSource::Polars(_))))
    );
    assert!(validate("inner").iter().all(|(_, source)| source.is_none()));
    // The choice being judged is not held to the word chosen for it.
    let how = option_offers(
        entry("LazyFrame.join"),
        &[("how", "cross"), ("validate", "m:m")],
    )
    .into_iter()
    .find(|option| option.parameter() == "how")
    .expect("how");
    assert!(
        how.words()
            .iter()
            .any(|word| word.word() == "inner" && word.refusal().is_none())
    );
}

#[test]
fn an_option_is_set_to_the_first_word_that_differs_from_its_default_and_polars_allows() {
    let starters = |id: &str, chosen: &[(&str, &str)]| -> Vec<(String, Option<String>)> {
        option_offers(entry(id), chosen)
            .iter()
            .map(|option| {
                (
                    option.parameter().to_owned(),
                    option.starter().map(str::to_owned),
                )
            })
            .collect()
    };
    let starter = |id: &str, chosen: &[(&str, &str)], name: &str| {
        starters(id, chosen)
            .into_iter()
            .find(|(parameter, _)| parameter == name)
            .unwrap_or_else(|| panic!("{id} has the option {name}"))
            .1
    };
    // A Boolean is set to the opposite of its default; a choice to the first of its other words.
    // Python writes `descending=False`, `nulls_last=False` and
    // `mapping_strategy="group_to_rows"` for `over`, and lists `join` after it.
    assert_eq!(
        starter("Expr.over", &[], "descending").as_deref(),
        Some("true")
    );
    assert_eq!(
        starter("Expr.over", &[], "nulls_last").as_deref(),
        Some("true")
    );
    assert_eq!(
        starter("Expr.over", &[], "mapping_strategy").as_deref(),
        Some("join")
    );
    // Beside `how="inner"` a validation of `m:1` is allowed. Beside an anti join Polars refuses
    // `m:1`, `1:m` and `1:1`, so the default `m:m` is the only word left; a cross join refuses
    // all of them.
    assert_eq!(
        starter("LazyFrame.join", &[("how", "inner")], "validate").as_deref(),
        Some("m:1")
    );
    assert_eq!(
        starter("LazyFrame.join", &[("how", "anti")], "validate"),
        None
    );
    assert_eq!(
        starter("LazyFrame.join", &[("how", "cross")], "validate"),
        None
    );
}

#[test]
fn an_option_that_cannot_be_added_says_why_with_the_refusal_of_its_first_other_word() {
    let find = |chosen: &[(&str, &str)], name: &str| {
        option_offers(entry("LazyFrame.join"), chosen)
            .into_iter()
            .find(|option| option.parameter() == name)
            .unwrap_or_else(|| panic!("join has the option {name}"))
    };
    // Beside a cross join Polars refuses `m:1` with its own reason, and the offer says it.
    let cross = find(&[("how", "cross")], "validate");
    let stuck = cross
        .stuck()
        .expect("validate cannot be added beside a cross join");
    assert!(matches!(stuck.source(), RefusalSource::Polars(_)));
    let first_other = cross
        .words()
        .iter()
        .find(|word| word.word() == "m:1")
        .and_then(|word| word.refusal().cloned());
    assert_eq!(Some(stuck), first_other);
    // An option that can be added has no reason it cannot.
    assert_eq!(find(&[("how", "inner")], "validate").stuck(), None);
}

#[test]
fn a_comparison_with_a_numeric_literal_gives_a_boolean_whether_or_not_the_literal_fits() {
    // The result of a comparison does not depend on the dtype of its operand.
    for (receiver, literal) in [
        (Representative::UInt8, Literal::Integer(1)),
        (Representative::UInt8, Literal::Integer(300)),
        (Representative::UInt8, Literal::Float(1.5)),
        (Representative::Int64, Literal::Integer(1)),
    ] {
        let slot = argument("Expr.gt", "other", receiver);
        let found = fit(&Candidate::Literal(literal.clone()), &slot).expect("a class");
        let said = found
            .verdict()
            .allowance()
            .and_then(|allowance| allowance.result())
            .and_then(|result| result.class());
        assert_eq!(
            said,
            Some(Representative::Boolean),
            "{literal:?} after {receiver}"
        );
    }
}

#[test]
fn a_candidate_that_stands_and_is_an_argument_has_the_verdict_of_the_argument_where_both_allow() {
    // `shift`'s `n` after an integer column is an argument, and in a select it is also the root of
    // an expression. A `1.0` literal there is allowed by both. The call it is given to gives one
    // value per row, where an expression that is a literal alone is a scalar.
    let insertion_point = InsertionPoint::new(select(), after(Representative::Int64));
    let as_argument = ArgumentSlot::new(entry("Expr.shift"), "n", insertion_point);
    let candidate = Candidate::Literal(Literal::Float(1.0));
    let verdict_in = |slot: Slot<'_>| fit(&candidate, &slot).expect("a class").verdict().clone();
    let argument_only = verdict_in(Slot::new(None, Some(as_argument)).expect("a slot"));
    let root_only = verdict_in(Slot::new(Some(select()), None).expect("a slot"));
    let both = verdict_in(Slot::new(Some(select()), Some(as_argument)).expect("a slot"));
    assert_eq!(
        root_only.allowance().expect("it may stand").result_length(),
        ResultLength::Scalar
    );
    assert_eq!(
        argument_only
            .allowance()
            .expect("it may stand")
            .result_length(),
        ResultLength::FrameLength
    );
    assert_eq!(both, argument_only);
    assert_ne!(both, root_only);
}

#[test]
fn a_candidate_that_stands_and_is_an_argument_is_refused_where_either_refuses() {
    // A string is not numeric for `sub`, which refuses it as an argument. The root of an expression
    // refuses what the rule of a filter's predicate refuses to end, which is not a refusal to
    // stand.
    let insertion_point = InsertionPoint::new(select(), after(Representative::Float64));
    let as_argument = ArgumentSlot::new(entry("Expr.sub"), "other", insertion_point);
    let string = Candidate::Literal(Literal::String("x".to_owned()));
    let by_argument = Slot::new(Some(select()), Some(as_argument)).expect("a slot");
    let found = fit(&string, &by_argument).expect("a class");
    assert!(found.verdict().refusal().is_some(), "{found:?}");
    // A function that refuses: `element` stands only in a pivot's aggregation, and Polars refuses a
    // column in it; an input there is refused by the function, whatever the argument says.
    let pivot = Context::step(Outer::PivotAggregate);
    let by_start = Slot::new(Some(pivot), None).expect("a slot");
    let column = fit(&Candidate::Column(Representative::Int64), &by_start).expect("a class");
    assert!(column.verdict().refusal().is_some(), "{column:?}");
    let allowed_argument = ArgumentSlot::new(entry("Expr.shift"), "n", insertion_point);
    let both = Slot::new(Some(pivot), Some(allowed_argument)).expect("a slot");
    let refused = fit(&Candidate::Column(Representative::Int64), &both).expect("a class");
    assert!(refused.verdict().refusal().is_some(), "{refused:?}");
}

#[test]
fn a_candidate_that_is_a_root_and_an_argument_may_end_as_its_own_expression_may() {
    // `shift`'s `n` stands in a select, where the call it is given to may end an expression. The
    // `1.0` given to it is also the root of the expression in a filter's predicate. That expression
    // may not end with a numeric value. Whether the candidate's own expression may end is that
    // expression's to say, and what the call gives is the argument's.
    let insertion_point = InsertionPoint::new(select(), after(Representative::Int64));
    let as_argument = ArgumentSlot::new(entry("Expr.shift"), "n", insertion_point);
    let candidate = Candidate::Literal(Literal::Float(1.0));
    let allowance_in = |slot: Slot<'_>| {
        fit(&candidate, &slot)
            .expect("a class")
            .verdict()
            .allowance()
            .expect("it may stand")
            .clone()
    };
    let filter = Some(Context::step(Outer::Filter));
    let argument_only = allowance_in(Slot::new(None, Some(as_argument)).expect("a slot"));
    let root_only = allowance_in(Slot::new(filter, None).expect("a slot"));
    let both = allowance_in(Slot::new(filter, Some(as_argument)).expect("a slot"));
    // The call may end an expression, and the literal may not end a predicate.
    assert!(argument_only.can_end().is_allowed());
    let refusal = root_only
        .can_end()
        .refusal()
        .expect("a numeric literal ends no predicate");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    // Both: what the call gives is the argument's, and whether the expression may end is that
    // expression's.
    assert_eq!(both.result_length(), argument_only.result_length());
    assert_eq!(both.result(), argument_only.result());
    assert_eq!(both.can_end(), root_only.can_end());
}

#[test]
fn a_candidate_fits_the_operand_of_and_and_or_only_where_some_operand_suits_the_receiver() {
    // What they follow decides whether a candidate given as the operand fits: none fits after a
    // float, a string or a date, and a Boolean or an integer fits after its own dtype. This is
    // the dtype table's verdict on the operand given; judging a step that gives none as one that
    // does is the offers' (`and_and_or_are_offered_only_where_some_operand_is_allowed`).
    for id in ["Expr.and_", "Expr.or_"] {
        for receiver in [
            Representative::Float64,
            Representative::String,
            Representative::Date,
        ] {
            for candidate in [
                Representative::Boolean,
                Representative::Int64,
                Representative::Float64,
            ] {
                let slot = argument(id, "others", receiver);
                let found = fit(&Candidate::Column(candidate), &slot).expect("a class");
                assert!(
                    found.verdict().refusal().is_some(),
                    "{candidate} after {receiver} for {id}: {found:?}"
                );
            }
        }
        for dtype in [Representative::Boolean, Representative::Int64] {
            let slot = argument(id, "others", dtype);
            let found = fit(&Candidate::Column(dtype), &slot).expect("a class");
            assert!(found.verdict().is_allowed(), "{dtype} for {id}: {found:?}");
        }
    }
}

#[test]
fn a_boolean_literal_has_the_class_boolean_and_a_list_has_the_class_python_types_it_as() {
    let other = argument("Expr.is_in", "other", Representative::Int64);
    let ints = Literal::List(vec![Literal::Integer(1), Literal::Integer(2)]);
    let found = fit(&Candidate::Literal(ints.clone()), &other).expect("a class");
    assert_eq!(found.dtype().name(), "List(Int64)");
    assert!(found.verdict().is_allowed(), "{found:?}");
    // A list is what `is_in` looks up, and the string it is not.
    let string = fit(
        &Candidate::Literal(Literal::String("[1, 2]".to_owned())),
        &other,
    )
    .expect("a class");
    assert!(!string.verdict().is_allowed(), "{string:?}");
    // Python reads no one dtype in a list of integers and strings, so it has no class to judge.
    let mixed = Literal::List(vec![Literal::Integer(1), Literal::String("a".to_owned())]);
    assert!(fit(&Candidate::Literal(mixed), &other).is_none());
    // A Boolean literal is a `Boolean`, which `and_` takes after a Boolean.
    let and = argument("Expr.and_", "others", Representative::Boolean);
    let boolean = fit(&Candidate::Literal(Literal::Boolean(true)), &and).expect("a class");
    assert_eq!(boolean.dtype(), Representative::Boolean);
    assert!(boolean.verdict().is_allowed(), "{boolean:?}");
}

#[test]
fn a_list_literal_that_a_parameter_holds_itself_fits_as_the_values_it_holds() {
    let list = |items: Vec<Literal>| Candidate::Literal(Literal::List(items));
    let integers = vec![Literal::Integer(1), Literal::Integer(3)];
    let floats = vec![Literal::Float(1.5), Literal::Float(2.5)];
    let mixed = vec![Literal::Float(2.5), Literal::Integer(9)];
    let text = vec![Literal::String("a".to_owned())];
    // The edges of a histogram, the one list of numeric values that a method takes: a numeric list,
    // which Polars casts to `Float64`, the empty one among them. A list of strings is a literal
    // of a list, which no edges are.
    let bins = argument("Expr.hist", "bins", Representative::Int64);
    for items in [integers.clone(), floats.clone(), mixed, Vec::new()] {
        let found = fit(&list(items.clone()), &bins).expect("a class");
        assert!(found.verdict().is_allowed(), "{items:?}: {found:?}");
    }
    let found = fit(&list(text), &bins).expect("a class");
    assert!(!found.verdict().is_allowed(), "{found:?}");
    // A float where the first item is an integer is a list Python types no dtype, which has no
    // class to judge.
    assert_eq!(
        fit(&list(vec![Literal::Integer(9), Literal::Float(2.5)]), &bins),
        None
    );
}
