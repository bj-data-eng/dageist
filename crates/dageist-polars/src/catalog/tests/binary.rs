//! The `bin` methods and `str.decode` built through the catalogue and executed on small tables,
//! against values worked out by hand from the bytes of each value, which the Python Polars
//! release gives too, and the dtypes that its docstrings name.

use polars::prelude::{
    DataFrame, DataType, IntoLazy, NULL, NamedFrom, PolarsResult, Series, col, df, lit,
};

use crate::catalog::{Argument, Arguments};

use super::build::{boolean, choice, expression_arg, method, no_arguments, run};

/// A column `b` of the binary values `values`.
fn binaries(values: &[Option<&[u8]>]) -> DataFrame {
    DataFrame::new(
        values.len(),
        vec![Series::new("b".into(), values.to_vec()).into()],
    )
    .expect("a column")
}

/// What `id` gives the column `name` of `frame`, or why Polars refuses it.
fn given_by(
    frame: &DataFrame,
    name: &str,
    id: &str,
    arguments: &Arguments,
) -> PolarsResult<Series> {
    let expr = method(id, col(name), arguments).expect("the method builds");
    let out = frame.clone().lazy().select([expr.alias("out")]).collect()?;
    Ok(out.column("out")?.as_materialized_series().clone())
}

fn of(frame: &DataFrame, id: &str, arguments: &Arguments) -> Series {
    given_by(frame, "b", id, arguments).expect("Polars runs the method")
}

fn booleans(column: &Series) -> Vec<Option<bool>> {
    column.bool().expect("Booleans").iter().collect()
}

fn unsigned(column: &Series) -> Vec<Option<u32>> {
    column.u32().expect("`UInt32` values").iter().collect()
}

fn floats(column: &Series) -> Vec<Option<f64>> {
    column.f64().expect("`Float64` values").iter().collect()
}

fn bytes(column: &Series) -> Vec<Option<Vec<u8>>> {
    column
        .binary()
        .expect("`Binary` values")
        .iter()
        .map(|value| value.map(<[u8]>::to_vec))
        .collect()
}

fn lists(column: &Series) -> Vec<Option<Vec<u32>>> {
    column
        .list()
        .expect("lists")
        .amortized_iter()
        .map(|list| list.map(|list| unsigned(list.as_ref()).into_iter().flatten().collect()))
        .collect()
}

fn some(values: &[Option<&[u8]>]) -> Vec<Option<Vec<u8>>> {
    values
        .iter()
        .map(|value| value.map(<[u8]>::to_vec))
        .collect()
}

fn given(parameters: &[(&'static str, Argument)]) -> Arguments {
    parameters
        .iter()
        .fold(Arguments::new(), |arguments, (name, argument)| {
            arguments.with(name, argument.clone())
        })
}

fn number(value: i64) -> Argument {
    expression_arg(lit(value))
}

#[test]
fn a_binary_value_is_searched_for_the_bytes_of_a_string_or_of_a_binary_value() {
    // `hello` holds `l` at the index 2, `lol` at 0, and an `é` is two bytes, so that `b` stands
    // at the byte 2 of `éb`.
    let frame = binaries(&[Some(b"hello"), Some(b"lol"), Some("éb".as_bytes()), None]);
    let sought = |id: &str, name: &'static str, text: &str| {
        of(&frame, id, &given(&[(name, expression_arg(lit(text)))]))
    };
    assert_eq!(
        booleans(&sought("Expr.bin.contains", "literal", "ll")),
        [Some(true), Some(false), Some(false), None]
    );
    assert_eq!(
        booleans(&sought("Expr.bin.starts_with", "prefix", "he")),
        [Some(true), Some(false), Some(false), None]
    );
    assert_eq!(
        booleans(&sought("Expr.bin.ends_with", "suffix", "lo")),
        [Some(true), Some(false), Some(false), None]
    );
    assert_eq!(
        unsigned(&sought("Expr.bin.find", "literal", "l")),
        [Some(2), Some(0), None, None]
    );
    assert_eq!(
        unsigned(&sought("Expr.bin.find", "literal", "b")),
        [None, None, Some(2), None]
    );
    // A binary value is looked for as a string is, and a null is found in no value.
    let beside = df!("p" => [Some("ell"), Some("x"), None, Some("a")])
        .expect("a column")
        .column("p")
        .expect("the column")
        .cast(&DataType::Binary)
        .expect("strings cast to bytes");
    let mut both = frame.clone();
    both.with_column(beside).expect("four rows");
    assert_eq!(
        booleans(&of(
            &both,
            "Expr.bin.contains",
            &given(&[("literal", expression_arg(col("p")))]),
        )),
        [Some(true), Some(false), None, None]
    );
    assert_eq!(
        booleans(&sought("Expr.bin.contains", "literal", "")),
        [Some(true), Some(true), Some(true), None]
    );
}

#[test]
fn many_patterns_are_found_at_byte_offsets_by_each_option() {
    let patterns = |first: &str, second: &str| {
        expression_arg(lit(Series::new("".into(), [first, second])).implode(false))
    };
    let found = |value: &[u8], arguments: &[(&'static str, Argument)]| {
        lists(&of(
            &binaries(&[Some(value), None]),
            "Expr.bin.find_many",
            &given(arguments),
        ))
    };
    // Matches that do not overlap are taken as each ends: `b` ends before `abc` does, so that
    // `abc` is found only where it is the leftmost match, and both where matches overlap.
    let either = [("patterns", patterns("abc", "b"))];
    assert_eq!(found(b"abc", &either), [Some(vec![1]), None]);
    let [given_patterns] = either;
    assert_eq!(
        found(
            b"abc",
            &[given_patterns.clone(), ("leftmost", boolean(true))]
        ),
        [Some(vec![0]), None]
    );
    assert_eq!(
        found(b"abc", &[given_patterns, ("overlapping", boolean(true))]),
        [Some(vec![1, 0]), None]
    );
    // `A` is found at the index 1 alone, and at 0 too where the case of ASCII letters is not told
    // apart.
    let upper = ("patterns", patterns("A", "Z"));
    assert_eq!(
        found(b"aA", std::slice::from_ref(&upper)),
        [Some(vec![1]), None]
    );
    assert_eq!(
        found(b"aA", &[upper, ("ascii_case_insensitive", boolean(true))]),
        [Some(vec![0, 1]), None]
    );
    // An offset counts bytes: `é` is two of them.
    assert_eq!(
        found("éb".as_bytes(), &[("patterns", patterns("b", "x"))]),
        [Some(vec![2]), None]
    );
}

#[test]
fn a_binary_value_and_a_string_are_decoded_by_the_encoding_given() {
    // `6162` in hex is the two bytes `ab`, and `YWI=` in base64 is too. `6162` in base64 is the
    // three bytes of its four digits of six bits, 58, 53, 58 and 54: `eb 5e b6`.
    let binary = binaries(&[Some(b"6162"), None]);
    let string = df!("b" => [Some("6162"), None]).expect("a column");
    for (frame, id) in [(&binary, "Expr.bin.decode"), (&string, "Expr.str.decode")] {
        let decoded =
            |encoding: &str| bytes(&of(frame, id, &given(&[("encoding", choice(encoding))])));
        assert_eq!(decoded("hex"), some(&[Some(b"ab"), None]), "{id}");
        assert_eq!(
            decoded("base64"),
            some(&[Some(&[0xeb, 0x5e, 0xb6]), None]),
            "{id}"
        );
    }
    assert_eq!(
        bytes(&of(
            &binaries(&[Some(b"YWI=")]),
            "Expr.bin.decode",
            &given(&[("encoding", choice("base64"))]),
        )),
        some(&[Some(b"ab")])
    );
}

#[test]
fn a_value_that_is_not_in_the_encoding_is_refused_unless_strict_is_false() {
    let binary = binaries(&[Some(b"zz"), Some(b"6162")]);
    let string = df!("b" => [Some("zz"), Some("6162")]).expect("a column");
    for (frame, id) in [(&binary, "Expr.bin.decode"), (&string, "Expr.str.decode")] {
        for encoding in ["hex", "base64"] {
            // `zz` is no hex digit, and two characters of base64 are a group that is not whole.
            let refused = given_by(frame, "b", id, &given(&[("encoding", choice(encoding))]));
            assert!(refused.is_err(), "{id} {encoding}");
        }
        let lenient = of(
            frame,
            id,
            &given(&[("encoding", choice("hex")), ("strict", boolean(false))]),
        );
        assert_eq!(bytes(&lenient), some(&[None, Some(b"ab")]), "{id}");
    }
}

#[test]
fn a_binary_value_is_encoded_as_a_string_of_hex_or_base64() {
    // `ab` is `6162` in hex and `YWI=` in base64, and the bytes `ff 00` are `ff00` and `/wA=`.
    let frame = binaries(&[Some(b"ab"), Some(&[0xff, 0x00]), None]);
    let encoded = |encoding: &str| -> Vec<Option<String>> {
        of(
            &frame,
            "Expr.bin.encode",
            &given(&[("encoding", choice(encoding))]),
        )
        .str()
        .expect("strings")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
    };
    let owned = |values: [Option<&str>; 3]| values.map(|value| value.map(str::to_owned));
    assert_eq!(encoded("hex"), owned([Some("6162"), Some("ff00"), None]));
    assert_eq!(encoded("base64"), owned([Some("YWI="), Some("/wA="), None]));
}

#[test]
fn a_size_is_a_count_of_bytes_divided_by_the_unit() {
    let frame = binaries(&[Some(b"abc"), Some(b""), None]);
    let sized = |unit: &str| of(&frame, "Expr.bin.size", &given(&[("unit", choice(unit))]));
    let bytes_counted = of(&frame, "Expr.bin.size", &no_arguments());
    assert_eq!(unsigned(&bytes_counted), [Some(3), Some(0), None]);
    assert_eq!(unsigned(&sized("b")), [Some(3), Some(0), None]);
    // Each unit is 1024 of the one before, and the size is a `Float64`.
    for (unit, divisor) in [
        ("kb", 1024.0),
        ("mb", 1_048_576.0),
        ("gb", 1_073_741_824.0),
        ("tb", 1_099_511_627_776.0),
    ] {
        assert_eq!(
            floats(&sized(unit)),
            [Some(3.0 / divisor), Some(0.0), None],
            "{unit}"
        );
    }
}

#[test]
fn the_bytes_of_a_value_are_read_as_a_dtype_in_the_byte_order_given() {
    // The bytes `01 00 00 00` are the `Int32` 1 in little-endian order and 2^24 in big-endian
    // order. A value of another size than the dtype's is null.
    let frame = binaries(&[Some(&[1, 0, 0, 0]), Some(&[1, 0]), None]);
    let read = |endianness: Option<&str>| -> Vec<Option<i32>> {
        let mut parameters = vec![("dtype", Argument::Dtype(DataType::Int32))];
        if let Some(endianness) = endianness {
            parameters.push(("endianness", choice(endianness)));
        }
        of(&frame, "Expr.bin.reinterpret", &given(&parameters))
            .i32()
            .expect("`Int32` values")
            .iter()
            .collect()
    };
    assert_eq!(read(None), [Some(1), None, None]);
    assert_eq!(read(Some("little")), [Some(1), None, None]);
    assert_eq!(read(Some("big")), [Some(16_777_216), None, None]);
}

#[test]
fn a_part_of_a_binary_value_is_taken_from_an_offset_for_a_length() {
    let frame = binaries(&[Some(b"abcdef"), Some(b"a"), None]);
    let sliced = |offset: i64, length: Option<i64>| {
        let mut parameters = vec![("offset", number(offset))];
        if let Some(length) = length {
            parameters.push(("length", number(length)));
        }
        bytes(&of(&frame, "Expr.bin.slice", &given(&parameters)))
    };
    assert_eq!(sliced(1, Some(2)), some(&[Some(b"bc"), Some(b""), None]));
    // Without a length the part runs to the end, and a negative offset counts from the end.
    assert_eq!(sliced(1, None), some(&[Some(b"bcdef"), Some(b""), None]));
    assert_eq!(sliced(-2, None), some(&[Some(b"ef"), Some(b"a"), None]));
    let null_length = bytes(&of(
        &frame,
        "Expr.bin.slice",
        &given(&[("offset", number(1)), ("length", expression_arg(lit(NULL)))]),
    ));
    assert_eq!(null_length, some(&[Some(b"bcdef"), Some(b""), None]));
}

#[test]
fn head_and_tail_keep_five_bytes_unless_told_and_drop_bytes_for_a_negative_count() {
    let frame = binaries(&[Some(b"abcdefg"), None]);
    let kept = |id: &str, count: Option<i64>| {
        let parameters: Vec<(&'static str, Argument)> = count
            .map(|count| ("n", number(count)))
            .into_iter()
            .collect();
        bytes(&of(&frame, id, &given(&parameters)))
    };
    assert_eq!(kept("Expr.bin.head", None), some(&[Some(b"abcde"), None]));
    assert_eq!(kept("Expr.bin.head", Some(2)), some(&[Some(b"ab"), None]));
    assert_eq!(kept("Expr.bin.head", Some(-4)), some(&[Some(b"abc"), None]));
    assert_eq!(kept("Expr.bin.tail", None), some(&[Some(b"cdefg"), None]));
    assert_eq!(kept("Expr.bin.tail", Some(2)), some(&[Some(b"fg"), None]));
    assert_eq!(kept("Expr.bin.tail", Some(-4)), some(&[Some(b"efg"), None]));
}

#[test]
fn a_byte_is_read_at_an_index_and_an_index_out_of_bounds_is_refused_unless_it_is_null() {
    // `a`, `b` and `c` are the bytes 97, 98 and 99.
    let frame = binaries(&[Some(b"abc"), Some(b"a"), None]);
    let read = |index: i64, null_on_oob: Option<bool>| -> PolarsResult<Vec<Option<u8>>> {
        let mut parameters = vec![("index", number(index))];
        if let Some(null_on_oob) = null_on_oob {
            parameters.push(("null_on_oob", boolean(null_on_oob)));
        }
        let column = given_by(&frame, "b", "Expr.bin.get", &given(&parameters))?;
        Ok(column.u8()?.iter().collect())
    };
    assert_eq!(read(0, None).unwrap(), [Some(97), Some(97), None]);
    assert_eq!(read(-1, None).unwrap(), [Some(99), Some(97), None]);
    assert!(read(1, None).is_err());
    assert!(read(1, Some(false)).is_err());
    assert_eq!(read(1, Some(true)).unwrap(), [Some(98), None, None]);
}

#[test]
fn a_table_of_no_rows_gives_each_dtype() {
    let frame = binaries(&[]);
    let dtype = |id: &str, parameters: &[(&'static str, Argument)]| {
        run(frame
            .clone()
            .lazy()
            .select([method(id, col("b"), &given(parameters))
                .expect("the method builds")
                .alias("out")]))
        .column("out")
        .expect("a column")
        .dtype()
        .clone()
    };
    assert_eq!(dtype("Expr.bin.size", &[]), DataType::UInt32);
    assert_eq!(dtype("Expr.bin.head", &[]), DataType::Binary);
    assert_eq!(
        dtype("Expr.bin.encode", &[("encoding", choice("hex"))]),
        DataType::String
    );
    assert_eq!(
        dtype("Expr.bin.get", &[("index", number(0))]),
        DataType::UInt8
    );
}
