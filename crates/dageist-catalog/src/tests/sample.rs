use dageist_engine_contract::{Call, NamedArgument, Rule, Value};

use crate::allowed::{SampleGiven, forbids_sample_given};
use crate::call::sample_given_refused;
use crate::{Counting, Role, entry};

/// Python refuses a call that gives both `n` and a `fraction` with its own words, and takes each of
/// the two alone and neither.
#[test]
fn sample_given_both_is_refused_with_pythons_words_and_one_or_neither_is_taken() {
    let words = "cannot specify both `n` and `fraction`";
    for (n, fraction, refused) in [
        (true, true, true),
        (true, false, false),
        (false, true, false),
        (false, false, false),
    ] {
        assert_eq!(
            forbids_sample_given(SampleGiven { n, fraction }),
            refused.then(|| (Rule::SampleTakesNOrAFraction, words.to_owned())),
            "n {n}, fraction {fraction}"
        );
    }
}

fn given_an_integer(parameter: &'static str) -> NamedArgument {
    NamedArgument::new(parameter, Value::Integer(1))
}

/// The refusal is at the `fraction` in either entry, a null literal counts as given, and no other
/// entry is refused by it.
#[test]
fn sample_is_refused_at_the_fraction_for_both_in_either_entry_and_no_other_entry_is() {
    for id in ["Expr.sample", "Expr.list.sample"] {
        let refused = |arguments: Vec<NamedArgument>| {
            sample_given_refused(
                &Call::from_parts(id, arguments),
                entry(id).expect("an entry"),
            )
        };
        let (at, rule, _) = refused(vec![given_an_integer("n"), given_an_integer("fraction")])
            .expect("both are refused");
        assert_eq!(
            (at, rule),
            (Some("fraction"), Rule::SampleTakesNOrAFraction)
        );
        let null = NamedArgument::new("n", Value::Boolean(None));
        assert!(refused(vec![null, given_an_integer("fraction")]).is_some());
        assert!(refused(vec![given_an_integer("n")]).is_none());
        assert!(refused(vec![given_an_integer("fraction")]).is_none());
        assert!(refused(vec![]).is_none());
    }
    let other = Call::from_parts(
        "Expr.head",
        vec![given_an_integer("n"), given_an_integer("fraction")],
    );
    assert!(sample_given_refused(&other, entry("Expr.head").expect("an entry")).is_none());
}

/// The marks of the two entries: the count and the fraction are roles, the fraction is given in
/// place of the count, `Expr.sample` takes each as a scalar and the sample of a list does not, and
/// only the sample of values is counted as a count of its own.
#[test]
fn the_entries_of_a_sample_carry_the_marks_that_say_how_each_parameter_is_read() {
    for id in ["Expr.sample", "Expr.list.sample"] {
        let held = entry(id).expect("an entry");
        let parameter = |name: &str| {
            held.parameters()
                .iter()
                .find(|parameter| parameter.name() == name)
                .expect("a parameter")
        };
        assert_eq!(parameter("n").role(), Role::Count, "{id}");
        assert_eq!(parameter("fraction").role(), Role::Share, "{id}");
        assert_eq!(parameter("fraction").in_place_of(), Some("n"), "{id}");
        assert!(parameter("seed").is_keyword_only(), "{id}");
        let takes_a_scalar = id == "Expr.sample";
        assert_eq!(!parameter("n").broadcasts(), takes_a_scalar, "{id}");
        assert_eq!(!parameter("fraction").broadcasts(), takes_a_scalar, "{id}");
    }
    assert_eq!(
        Counting::of(entry("Expr.sample").expect("an entry"), &[]),
        Some(Counting::Sampled)
    );
    assert_eq!(
        Counting::of(entry("Expr.list.sample").expect("an entry"), &[]),
        None
    );
}
