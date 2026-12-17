//! The ten methods that give a value of their own, built through the catalogue and run on small
//! tables. The expected values are written here by hand: each is a value the Unicode standard, a
//! hexadecimal or base64 table, arithmetic or Python Polars 2.2.0 gives, and the test says which.

use polars::prelude::{DataFrame, DataType, Expr, IntoLazy, col, df, lit};

use crate::catalog::{Argument, Arguments};
use dageist_engine_contract::BuildError;

use super::build::{
    choice, dtype_of, expression_arg, floats, integers, method, no_arguments, run, string,
};

/// The frame `frame` selected through `expression`, as the column `out`.
fn selected(frame: &DataFrame, expression: Expr) -> DataFrame {
    run(frame.clone().lazy().select([expression.alias("out")]))
}

fn strings(frame: &DataFrame, id: &str, arguments: &Arguments) -> Vec<Option<String>> {
    let expression = method(id, col("t"), arguments).expect("the method builds");
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .str()
        .expect("text")
        .iter()
        .map(|value| value.map(str::to_owned))
        .collect()
}

fn booleans(frame: &DataFrame, id: &str) -> Vec<Option<bool>> {
    let expression = method(id, col("x"), &no_arguments()).expect("the method builds");
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .bool()
        .expect("flags")
        .iter()
        .collect()
}

fn unsigned(frame: &DataFrame, expression: Expr) -> Vec<Option<u64>> {
    selected(frame, expression)
        .column("out")
        .expect("a column")
        .u64()
        .expect("unsigned whole numbers")
        .iter()
        .collect()
}

fn some(values: &[&str]) -> Vec<Option<String>> {
    values
        .iter()
        .map(|value| Some((*value).to_owned()))
        .collect()
}

fn assert_close(found: &[Option<f64>], expected: &[f64], what: &str) {
    assert_eq!(found.len(), expected.len(), "{what}: {found:?}");
    for (found, expected) in found.iter().zip(expected) {
        let found = found.expect("a value");
        assert!(
            (found - expected).abs() < 1e-9,
            "{what}: {found} is not {expected}"
        );
    }
}

fn given(name: &'static str, argument: Argument) -> Arguments {
    Arguments::new().with(name, argument)
}

/// A value is a peak where it is greater than the value before and the value after it, and a
/// trough where it is less than both. The table gives the two a different answer in every row, so
/// a method built as the other does not give the values of its own. The ends of Polars 2.2.0 are
/// the ends of the table's own rows: both of these are what `pl.col("x").peak_max()` and
/// `peak_min()` give of `[3, 1, 2, 5, 1, 4]` in that release.
#[test]
fn a_peak_is_a_value_above_its_neighbours_and_a_trough_one_below_them() {
    let frame = df!("x" => [3_i64, 1, 2, 5, 1, 4]).unwrap();
    assert_eq!(
        booleans(&frame, "Expr.peak_max"),
        [true, false, false, true, false, true].map(Some)
    );
    assert_eq!(
        booleans(&frame, "Expr.peak_min"),
        [false, true, false, false, true, false].map(Some)
    );
    let built = method("Expr.peak_max", col("i"), &no_arguments()).unwrap();
    assert_eq!(dtype_of(&built), DataType::Boolean);
}

/// The bytes of "é" are `c3 a9` and of "hello" are `68 65 6c 6c 6f`, which hexadecimal writes with
/// two digits for a byte and base64 writes as `w6k=` and `aGVsbG8=`.
#[test]
fn encode_writes_the_bytes_of_a_string_in_hexadecimal_or_in_base64() {
    let frame = df!("t" => ["hello", "", "\u{e9}", "a"]).unwrap();
    let hex = given("encoding", choice("hex"));
    assert_eq!(
        strings(&frame, "Expr.str.encode", &hex),
        some(&["68656c6c6f", "", "c3a9", "61"])
    );
    let base64 = given("encoding", choice("base64"));
    assert_eq!(
        strings(&frame, "Expr.str.encode", &base64),
        some(&["aGVsbG8=", "", "w6k=", "YQ=="])
    );
    let missing = method("Expr.str.encode", col("t"), &no_arguments());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "encoding"
    ));
}

/// The ligature U+FB01 is one character that only the two compatibility forms write as "fi", and
/// "e" with U+0301 after it is written as the one character U+00E9 by the two composing forms and
/// as the two by the two decomposing forms. These are the values the Unicode standard gives each
/// form, and the form of no word is `NFC`.
#[test]
fn normalize_writes_a_string_in_the_form_it_is_given() {
    let ligature = "\u{fb01}";
    let composed = "\u{e9}";
    let decomposed = "e\u{301}";
    let frame = df!("t" => [ligature, composed, decomposed]).unwrap();
    let in_form = |word: &str| strings(&frame, "Expr.str.normalize", &given("form", choice(word)));
    assert_eq!(in_form("NFC"), some(&[ligature, composed, composed]));
    assert_eq!(in_form("NFD"), some(&[ligature, decomposed, decomposed]));
    assert_eq!(in_form("NFKC"), some(&["fi", composed, composed]));
    assert_eq!(in_form("NFKD"), some(&["fi", decomposed, decomposed]));
    assert_eq!(
        strings(&frame, "Expr.str.normalize", &no_arguments()),
        some(&[ligature, composed, composed]),
        "the form of no word is NFC"
    );
}

#[test]
fn from_code_point_writes_the_character_of_each_code_point() {
    let frame = df!("t" => [97_i64, 98, 233, 128_512]).unwrap();
    assert_eq!(
        strings(&frame, "Expr.str.from_code_point", &no_arguments()),
        some(&["a", "b", "\u{e9}", "\u{1f600}"])
    );
}

#[test]
fn json_path_match_reads_the_value_at_a_path_and_gives_null_where_there_is_none() {
    let frame = df!(
        "t" => [
            Some(r#"{"a":1,"b":{"c":"x"}}"#),
            Some(r#"{"a":2}"#),
            Some("not json"),
            None,
        ]
    )
    .unwrap();
    let at = |path: &str| {
        strings(
            &frame,
            "Expr.str.json_path_match",
            &given("json_path", string(path)),
        )
    };
    assert_eq!(
        at("$.a"),
        [Some("1".to_owned()), Some("2".to_owned()), None, None]
    );
    assert_eq!(at("$.b.c"), [Some("x".to_owned()), None, None, None]);
    assert_eq!(at("$.q"), [None, None, None, None]);
    let missing = method("Expr.str.json_path_match", col("t"), &no_arguments());
    assert!(matches!(
        missing,
        Err(BuildError::Missing { parameter }) if parameter == "json_path"
    ));
}

/// The quotient rounded toward zero: -7 divided by 2 is -3.5, which is -3, where the floor is -4.
#[test]
fn truncdiv_rounds_the_quotient_toward_zero_where_floordiv_rounds_it_down() {
    let frame = df!("x" => [-7_i64, 7, -7, 0], "y" => [2_i64, 2, -2, 3]).unwrap();
    let other = given("other", expression_arg(col("y")));
    let truncated = method("Expr.truncdiv", col("x"), &other).unwrap();
    assert_eq!(
        integers(&selected(&frame, truncated), "out"),
        [Some(-3), Some(3), Some(3), Some(0)]
    );
    let floored = method("Expr.floordiv", col("x"), &other).unwrap();
    assert_eq!(
        integers(&selected(&frame, floored), "out"),
        [Some(-4), Some(3), Some(3), Some(0)]
    );
    let float_frame = df!("x" => [-7.5_f64, 7.5, -0.5]).unwrap();
    let by_two = given("other", expression_arg(lit(2.0_f64)));
    let truncated = method("Expr.truncdiv", col("x"), &by_two).unwrap();
    assert_eq!(
        floats(&selected(&float_frame, truncated), "out"),
        [Some(-3.0), Some(3.0), Some(-0.0)]
    );
}

#[test]
fn log10_is_the_logarithm_to_the_base_ten() {
    let frame = df!("x" => [1.0_f64, 10.0, 1000.0, 0.1]).unwrap();
    let expression = method("Expr.log10", col("x"), &no_arguments()).unwrap();
    assert_close(
        &floats(&selected(&frame, expression), "out"),
        &[0.0, 1.0, 3.0, -1.0],
        "log10",
    );
    let narrow = method("Expr.log10", col("i"), &no_arguments()).unwrap();
    assert_eq!(dtype_of(&narrow), DataType::Float64);
}

/// `x * log(y, base)`, which is 0 where `x` is 0: 2 times the logarithm of 8 to the base 2 is
/// 2 * 3 and 3 times the logarithm of 4 is 3 * 2, and to the base of no number it is the natural
/// logarithm, which is 2.0794415416798357 for 8 and 1.3862943611198906 for 4.
#[test]
fn x_log_y_is_x_times_the_logarithm_of_y_to_the_base_it_is_given() {
    let frame = df!("x" => [2.0_f64, 0.0, 3.0], "y" => [8.0_f64, 5.0, 4.0]).unwrap();
    let y = expression_arg(col("y"));
    let to_two = Arguments::new()
        .with("y", y.clone())
        .with("base", Argument::Float(2.0));
    let built = method("Expr.x_log_y", col("x"), &to_two).unwrap();
    assert_close(
        &floats(&selected(&frame, built), "out"),
        &[6.0, 0.0, 6.0],
        "base 2",
    );
    let to_ten = Arguments::new()
        .with("y", y.clone())
        .with("base", Argument::Integer(10));
    let built = method("Expr.x_log_y", col("x"), &to_ten).unwrap();
    assert_close(
        &floats(&selected(&frame, built), "out"),
        &[1.806_179_973_983_886_9, 0.0, 1.806_179_973_983_886_9],
        "base 10",
    );
    let natural = given("y", y);
    let built = method("Expr.x_log_y", col("x"), &natural).unwrap();
    assert_close(
        &floats(&selected(&frame, built), "out"),
        &[2.0 * 8.0_f64.ln(), 0.0, 3.0 * 4.0_f64.ln()],
        "the natural base",
    );
}

/// The values of `hash` of 1, 2 and 3 as `pl.col("x").hash(seed=...)` gives them in Python Polars
/// 2.2.0, which the pinned source of this repository is, and the seed changes every one.
#[test]
fn hash_gives_the_values_python_polars_gives_for_the_seed_it_is_given() {
    let frame = df!("x" => [1_i64, 2, 3]).unwrap();
    let hashed = |arguments: &Arguments| {
        let built = method("Expr.hash", col("x"), arguments).unwrap();
        unsigned(&frame, built)
    };
    let built = method("Expr.hash", col("i"), &no_arguments()).unwrap();
    assert_eq!(dtype_of(&built), DataType::UInt64);
    let seed_zero = [
        6_347_099_672_307_910_234_u64,
        3_052_812_073_301_125_152,
        10_512_914_336_335_138_767,
    ]
    .map(Some);
    let seed_one = [
        16_564_386_387_562_501_746_u64,
        12_870_917_244_971_490_459,
        9_084_638_383_863_451_675,
    ]
    .map(Some);
    let seed_seven = [
        1_448_548_206_109_210_029_u64,
        16_253_891_592_993_813_284,
        865_751_719_314_092_999,
    ]
    .map(Some);
    assert_eq!(hashed(&no_arguments()), seed_zero, "the seed of none is 0");
    assert_eq!(hashed(&given("seed", Argument::Integer(0))), seed_zero);
    assert_eq!(hashed(&given("seed", Argument::Integer(1))), seed_one);
    assert_eq!(hashed(&given("seed", Argument::Integer(7))), seed_seven);
}

#[test]
fn hash_refuses_a_negative_seed_as_the_unsigned_one_of_python_does() {
    let refused = method("Expr.hash", col("x"), &given("seed", Argument::Integer(-1)));
    assert!(matches!(
        refused,
        Err(BuildError::OutOfRange { parameter, .. }) if parameter == "seed"
    ));
    let largest = method(
        "Expr.hash",
        col("x"),
        &given("seed", Argument::Integer(i64::MAX)),
    );
    assert!(largest.is_ok());
}
