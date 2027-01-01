//! How a refusal writes a class of dtypes where it holds no dtype of the class in full: Polars'
//! name for it with no time unit, time zone, precision, scale, field or width that the class does
//! not say. The spellings are written here by hand, one for every class.

use dageist_catalog::allowed::{Inner, Representative as R};

#[test]
fn every_class_is_written_as_polars_names_it_with_no_parameter_the_class_does_not_say() {
    let spellings: [(R, &str); 78] = [
        (R::Int8, "Int8"),
        (R::Int16, "Int16"),
        (R::Int32, "Int32"),
        (R::Int64, "Int64"),
        (R::Int128, "Int128"),
        (R::UInt8, "UInt8"),
        (R::UInt16, "UInt16"),
        (R::UInt32, "UInt32"),
        (R::UInt64, "UInt64"),
        (R::UInt128, "UInt128"),
        (R::Float16, "Float16"),
        (R::Float32, "Float32"),
        (R::Float64, "Float64"),
        (R::String, "String"),
        (R::Boolean, "Boolean"),
        (R::Date, "Date"),
        (R::Time, "Time"),
        (R::Datetime, "Datetime"),
        (R::DatetimeZoned, "Datetime"),
        (R::Duration, "Duration"),
        (R::Decimal, "Decimal"),
        (R::Binary, "Binary"),
        (R::Categorical, "Categorical"),
        (R::Enum, "Enum"),
        (R::Null, "Null"),
        (R::Struct, "Struct"),
        (R::List(Inner::Int8), "List(Int8)"),
        (R::List(Inner::Int16), "List(Int16)"),
        (R::List(Inner::Int32), "List(Int32)"),
        (R::List(Inner::Int64), "List(Int64)"),
        (R::List(Inner::Int128), "List(Int128)"),
        (R::List(Inner::UInt8), "List(UInt8)"),
        (R::List(Inner::UInt16), "List(UInt16)"),
        (R::List(Inner::UInt32), "List(UInt32)"),
        (R::List(Inner::UInt64), "List(UInt64)"),
        (R::List(Inner::UInt128), "List(UInt128)"),
        (R::List(Inner::Float16), "List(Float16)"),
        (R::List(Inner::Float32), "List(Float32)"),
        (R::List(Inner::Float64), "List(Float64)"),
        (R::List(Inner::String), "List(String)"),
        (R::List(Inner::Binary), "List(Binary)"),
        (R::List(Inner::Categorical), "List(Categorical)"),
        (R::List(Inner::Enum), "List(Enum)"),
        (R::List(Inner::Boolean), "List(Boolean)"),
        (R::List(Inner::Date), "List(Date)"),
        (R::List(Inner::Time), "List(Time)"),
        (R::List(Inner::Datetime), "List(Datetime)"),
        (R::List(Inner::DatetimeZoned), "List(Datetime)"),
        (R::List(Inner::Duration), "List(Duration)"),
        (R::List(Inner::Null), "List(Null)"),
        (R::List(Inner::Decimal), "List(Decimal)"),
        (R::List(Inner::Struct), "List(Struct)"),
        (R::Array(Inner::Int8), "Array(Int8)"),
        (R::Array(Inner::Int16), "Array(Int16)"),
        (R::Array(Inner::Int32), "Array(Int32)"),
        (R::Array(Inner::Int64), "Array(Int64)"),
        (R::Array(Inner::Int128), "Array(Int128)"),
        (R::Array(Inner::UInt8), "Array(UInt8)"),
        (R::Array(Inner::UInt16), "Array(UInt16)"),
        (R::Array(Inner::UInt32), "Array(UInt32)"),
        (R::Array(Inner::UInt64), "Array(UInt64)"),
        (R::Array(Inner::UInt128), "Array(UInt128)"),
        (R::Array(Inner::Float16), "Array(Float16)"),
        (R::Array(Inner::Float32), "Array(Float32)"),
        (R::Array(Inner::Float64), "Array(Float64)"),
        (R::Array(Inner::String), "Array(String)"),
        (R::Array(Inner::Binary), "Array(Binary)"),
        (R::Array(Inner::Categorical), "Array(Categorical)"),
        (R::Array(Inner::Enum), "Array(Enum)"),
        (R::Array(Inner::Boolean), "Array(Boolean)"),
        (R::Array(Inner::Date), "Array(Date)"),
        (R::Array(Inner::Time), "Array(Time)"),
        (R::Array(Inner::Datetime), "Array(Datetime)"),
        (R::Array(Inner::DatetimeZoned), "Array(Datetime)"),
        (R::Array(Inner::Duration), "Array(Duration)"),
        (R::Array(Inner::Null), "Array(Null)"),
        (R::Array(Inner::Decimal), "Array(Decimal)"),
        (R::Array(Inner::Struct), "Array(Struct)"),
    ];
    // The table holds every class once.
    assert_eq!(spellings.len(), R::ALL.len());
    for class in R::ALL {
        assert_eq!(
            spellings.iter().filter(|(held, _)| *held == class).count(),
            1,
            "{class:?}"
        );
    }
    for (class, spelling) in spellings {
        assert_eq!(class.class_name(), spelling, "{class:?}");
    }
}
