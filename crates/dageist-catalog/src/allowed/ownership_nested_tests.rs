//! Catalogue classes, widths and measured refusal restoration.

use crate::allowed::{Inner, Representative, ResultDtype, dtype_name};
use dageist_engine_contract::{Dtype, Field, TimeUnit};

/// The twenty-three scalar dtypes the tables cover: every integer dtype, the float dtypes,
/// `String`, `Boolean`, `Date`, `Time`, `Datetime` naive and time-zone-aware, `Duration`, `Null`,
/// `Decimal` and `Binary`.
fn scalars() -> Vec<Dtype> {
    vec![
        Dtype::Int8,
        Dtype::Int16,
        Dtype::Int32,
        Dtype::Int64,
        Dtype::Int128,
        Dtype::UInt8,
        Dtype::UInt16,
        Dtype::UInt32,
        Dtype::UInt64,
        Dtype::UInt128,
        Dtype::Float16,
        Dtype::Float32,
        Dtype::Float64,
        Dtype::String,
        Dtype::Boolean,
        Dtype::Date,
        Dtype::Time,
        Dtype::Datetime(TimeUnit::Microseconds, None),
        Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
        Dtype::Duration(TimeUnit::Microseconds),
        Dtype::Null,
        Dtype::Decimal(10, 2),
        Dtype::Binary,
    ]
}

fn list(inner: &Dtype) -> Dtype {
    Dtype::List(Box::new(inner.clone()))
}

fn array(inner: &Dtype, width: usize) -> Dtype {
    Dtype::Array(Box::new(inner.clone()), width)
}

#[test]
fn the_names_the_tables_already_hold_keep_their_classes() {
    for name in ["List(Int64)", "List(String)", "Array(Int64, 2)"] {
        let class = Representative::from_name(name).expect("a class");
        assert_eq!(class.name(), name);
    }
    // A list of an integer dtype other than `Int64` is its own class, and not the list of `Int64`.
    assert_ne!(
        Representative::of(&list(&Dtype::Int8)),
        Representative::of(&list(&Dtype::Int64))
    );
}

#[test]
fn an_array_is_one_class_whatever_its_width() {
    for inner in scalars() {
        let wider = array(&inner, 5);
        let measured = array(&inner, 2);
        assert_eq!(
            Representative::of(&wider),
            Representative::of(&measured),
            "{}",
            dtype_name(&wider)
        );
        assert_eq!(
            Representative::of_name(&dtype_name(&wider)),
            Representative::of(&measured)
        );
    }
    assert!(Representative::of(&array(&Dtype::Int64, 2)).is_some());
}

#[test]
fn the_unit_and_the_zone_of_an_element_do_not_make_another_class() {
    for (other, same) in [
        (
            Dtype::Datetime(TimeUnit::Nanoseconds, None),
            Dtype::Datetime(TimeUnit::Microseconds, None),
        ),
        (
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
            Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
        ),
        (
            Dtype::Duration(TimeUnit::Nanoseconds),
            Dtype::Duration(TimeUnit::Microseconds),
        ),
        (Dtype::Decimal(20, 5), Dtype::Decimal(10, 2)),
    ] {
        let other = list(&other);
        let same = list(&same);
        assert!(Representative::of(&same).is_some());
        assert_eq!(
            Representative::of(&other),
            Representative::of(&same),
            "{}",
            dtype_name(&other)
        );
        assert_eq!(
            Representative::of_name(&dtype_name(&other)),
            Representative::of(&same)
        );
    }
}

#[test]
fn a_list_or_an_array_of_a_list_or_an_array_has_no_class() {
    for inner in [list(&Dtype::Int64), array(&Dtype::Int64, 2)] {
        for nested in [list(&inner), array(&inner, 2)] {
            assert_eq!(
                Representative::of(&nested),
                None,
                "{} is beyond one level",
                dtype_name(&nested)
            );
            assert_eq!(Representative::of_name(&dtype_name(&nested)), None);
            assert_eq!(ResultDtype::of_dtype(nested.clone()).class(), None);
        }
    }
}

#[test]
fn measured_refusal_restoration_preserves_both_catalogue_dtype_spellings() {
    use crate::allowed::table::{Outcome, Reason, restored};
    use dageist_engine_contract::Stage;

    let reason = |class: Representative| {
        Outcome::Refused(Reason {
            stage: Stage::SchemaResolution,
            text: format!("{} ({})", class.example_dtype(), class.name()),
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

#[test]
fn a_list_or_an_array_of_a_struct_of_any_fields_is_of_one_class() {
    let fields = [
        vec![Field::new("x", Dtype::Int64)],
        vec![
            Field::new("key", Dtype::String),
            Field::new("value", list(&Dtype::Date)),
        ],
        Vec::new(),
    ];
    for fields in fields {
        let held = Dtype::Struct(fields);
        for (nested, class) in [
            (list(&held), Representative::List(Inner::Struct)),
            (array(&held, 7), Representative::Array(Inner::Struct)),
        ] {
            assert_eq!(Representative::of(&nested), Some(class), "{nested}");
            assert_eq!(ResultDtype::of_dtype(nested.clone()).class(), Some(class));
        }
    }
}

#[test]
fn a_result_of_a_list_of_structs_gives_the_fields_it_is_given_and_none_otherwise() {
    let measured = Representative::List(Inner::Struct);
    let fields = Dtype::Struct(vec![Field::new("key", Dtype::Date)]);
    let filled = ResultDtype::of_class(measured).with_element_struct(Some(&fields), None);
    assert_eq!(filled.dtype(), Some(&list(&fields)));
    let unknown = ResultDtype::of_class(measured).with_element_struct(None, None);
    assert_eq!((unknown.dtype(), unknown.class()), (None, Some(measured)));
    assert_eq!(unknown.to_string(), "List(Struct)");
    assert_eq!(Representative::of_name("List(Struct)"), Some(measured));
    // A list of lists of structs has no class, and holds `?` in the place of the `Struct`.
    let nested = list(&list(&Representative::Struct.example_dtype()));
    let unknown = ResultDtype::of_dtype(nested).with_element_struct(None, None);
    assert_eq!(unknown.to_string(), "List(List(?))");
    // A result that holds no inner `Struct` is as it is.
    let scalar = ResultDtype::of_class(Representative::Int64);
    assert_eq!(
        scalar.clone().with_element_struct(Some(&fields), None),
        scalar
    );
}
