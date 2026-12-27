//! The classes of lists and arrays: one for each scalar inner dtype the tables cover.

use dageist_polars::polars_types::polars_example_dtype;

use super::local::offer;

use std::collections::BTreeSet;

use polars::prelude::{DataType, TimeUnit, TimeZone};

use dageist_catalog::allowed::{Inner, Representative, ResultDtype, dtype_name};
use dageist_polars::polars_types::from_polars_dtype;

/// The twenty-three scalar dtypes the tables cover, each as Polars writes it: every integer dtype,
/// the floats, `String`, `Boolean`, the temporal dtypes, `Null`, a decimal and
/// `Binary`.
fn scalars() -> Vec<DataType> {
    vec![
        DataType::Int8,
        DataType::Int16,
        DataType::Int32,
        DataType::Int64,
        DataType::Int128,
        DataType::UInt8,
        DataType::UInt16,
        DataType::UInt32,
        DataType::UInt64,
        DataType::UInt128,
        DataType::Float16,
        DataType::Float32,
        DataType::Float64,
        DataType::String,
        DataType::Boolean,
        DataType::Date,
        DataType::Time,
        DataType::Datetime(TimeUnit::Microseconds, None),
        DataType::Datetime(TimeUnit::Microseconds, Some(TimeZone::UTC)),
        DataType::Duration(TimeUnit::Microseconds),
        DataType::Null,
        DataType::Decimal(10, 2),
        DataType::Binary,
    ]
}

fn list(inner: &DataType) -> DataType {
    DataType::List(Box::new(inner.clone()))
}

fn array(inner: &DataType, width: usize) -> DataType {
    DataType::Array(Box::new(inner.clone()), width)
}

#[test]
fn a_list_and_an_array_of_each_scalar_dtype_is_a_class_of_its_own() {
    let mut names = BTreeSet::new();
    for inner in scalars() {
        for nested in [list(&inner), array(&inner, 2)] {
            let runtime = from_polars_dtype(&nested);
            let class = Representative::of(&runtime)
                .unwrap_or_else(|| panic!("{} is a class of the tables", dtype_name(&runtime)));
            // The class writes itself as Polars writes the dtype the tables measured it on.
            assert_eq!(class.name(), dtype_name(&runtime), "{nested:?}");
            assert_eq!(polars_example_dtype(class), nested, "{nested:?}");
            assert_eq!(
                Representative::of(&from_polars_dtype(&polars_example_dtype(class))),
                Some(class),
            );
            assert_eq!(Representative::from_name(class.name()), Some(class));
            assert_eq!(Representative::of_name(class.name()), Some(class));
            assert_eq!(
                ResultDtype::of_dtype(runtime.clone()).class(),
                Some(class),
                "a result that is {}",
                class.name()
            );
            assert!(
                names.insert(class.name()),
                "{} is named twice",
                class.name()
            );
        }
    }
    assert_eq!(names.len(), 46, "a list and an array of each of 23 dtypes");
}

#[test]
fn a_cast_is_allowed_as_polars_allows_it_and_gives_the_dtype_it_is_given_after_any_list_or_array() {
    use polars::prelude::{DataType, Expr, col};

    use dageist_catalog::allowed::{Context, Outer, ResultLength};
    use dageist_editor::allowed::{After, Chosen, InsertionPoint, Verdict};
    use dageist_engine_contract::RefusalSource;

    use super::probe::measure;
    use super::sample::Frames;
    let cast = dageist_catalog::entry("Expr.cast").expect("an entry");
    let mut wrong = Vec::new();
    for receiver in Representative::ALL
        .into_iter()
        .filter(|class| class.is_nested())
    {
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: receiver,
                result_length: ResultLength::FrameLength,
            },
        );
        // The dtypes the tables hold a word for: a cast to an array needs rows of its width, which
        // the data decide.
        for given in [
            Representative::List(Inner::Int64),
            Representative::List(Inner::String),
            Representative::Int64,
            Representative::String,
        ] {
            let target: Expr = col("a").strict_cast(polars_example_dtype(given));
            let frames = Frames::new(receiver, receiver, &DataType::Int64);
            let polars = measure(
                &|frames, empty| Ok(frames.left(empty).select([target.clone()])),
                &frames,
            );
            let verdict = offer(
                cast,
                &insertion_point,
                &Chosen::default().with_options(&[("dtype", given.name())]),
            );
            let said = match (&verdict, &polars) {
                // What a rule refuses is stricter than Polars, and is not asked of it.
                (Verdict::Refused(refusal), _)
                    if matches!(refusal.source(), RefusalSource::Rule(_)) =>
                {
                    None
                }
                (Verdict::Allowed(allowance), Ok(_)) => {
                    (allowance.result().map(ToString::to_string).as_deref() != Some(given.name()))
                        .then(|| format!("gives {:?}", allowance.result()))
                }
                (Verdict::Allowed(_), Err(reason)) => {
                    Some(format!("is allowed and Polars refuses it: {}", reason.text))
                }
                (Verdict::Refused(refusal), Ok(_)) => Some(format!(
                    "is refused and Polars allows it: {}",
                    refusal.reason()
                )),
                (Verdict::Refused(_), Err(_)) => None,
            };
            if let Some(said) = said {
                wrong.push(format!("a cast of {receiver} to {given} {said}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} casts differ from Polars:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_refusal_read_from_the_class_that_stands_for_a_list_names_the_dtype_that_was_asked() {
    use dageist_catalog::allowed::{Context, Outer, ResultLength};
    use dageist_editor::allowed::{After, Chosen, InsertionPoint, Verdict};
    // Polars refuses `approx_n_unique` of an array, in words that name the dtype of the array.
    let entry = dageist_catalog::entry("Expr.approx_n_unique").expect("an entry");
    for asked in [
        Representative::Array(Inner::Date),
        Representative::Array(Inner::DatetimeZoned),
        Representative::Array(Inner::String),
    ] {
        let insertion_point = InsertionPoint::new(
            Context::step(Outer::Select),
            After::Value {
                dtype: asked,
                result_length: ResultLength::FrameLength,
            },
        );
        let Verdict::Refused(refusal) = offer(entry, &insertion_point, &Chosen::default()) else {
            panic!("Polars refuses it of {asked}");
        };
        let measured = polars_example_dtype(Representative::Array(Inner::Int64)).to_string();
        assert!(
            refusal
                .reason()
                .contains(&polars_example_dtype(asked).to_string())
                && !refusal.reason().contains(&measured),
            "the refusal of {asked} names {measured} and not it: {}",
            refusal.reason()
        );
    }
}

#[test]
fn measured_refusal_restoration_matches_both_pinned_dtype_spellings() {
    use dageist_catalog::allowed::table::{Outcome, Reason, restored};
    use dageist_engine_contract::Stage;

    let reason = |class: Representative| {
        Outcome::Refused(Reason {
            stage: Stage::SchemaResolution,
            text: format!("{} ({})", polars_example_dtype(class), class.name()),
        })
    };
    let list = Representative::List(Inner::Int64);
    let array = Representative::Array(Inner::Int64);
    for class in Representative::ALL {
        let other = if class == list { array } else { list };
        assert_eq!(
            restored(&reason(other), &[Some(class)], &[Some(other)]),
            reason(class),
        );
        assert_eq!(
            restored(&reason(class), &[Some(other)], &[Some(class)]),
            reason(other),
        );
    }
}
