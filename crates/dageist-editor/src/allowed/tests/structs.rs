//! What the tables and the rules say of a struct whose fields the expression does not know, and of
//! a struct made of the columns of the other table, against Polars' own refusals.

use super::local::offer;

use crate::allowed::{
    After, Chosen, Ending, Fields, InsertionPoint, StructArgument, Unknown, Verdict,
};
use dageist_catalog::allowed::{Context, Nested, Outer, Representative, ResultLength};
use dageist_engine_contract::{Categories, Dtype, EnumCategories, Field, RefusalSource, Rule};

fn entry(id: &str) -> &'static dageist_catalog::Entry {
    dageist_catalog::entry(id).unwrap_or_else(|| panic!("no entry {id}"))
}

fn after_a_struct() -> InsertionPoint {
    InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::Struct,
            result_length: ResultLength::FrameLength,
        },
    )
}

fn xy() -> Fields {
    Fields::of_dtype(&Dtype::Struct(vec![
        Field::new("x", Dtype::Int64),
        Field::new("y", Dtype::String),
    ]))
    .expect("a struct")
}

fn allowed(verdict: &Verdict) -> &crate::allowed::Allowance {
    verdict
        .allowance()
        .unwrap_or_else(|| panic!("allowed: {verdict:?}"))
}

#[test]
fn a_call_that_reads_drops_or_renames_the_fields_of_a_struct_whose_fields_are_not_known_cannot_say_whether_it_ends_there()
 {
    // What Polars says of a name depends on the fields, which a pivot's values hide from the
    // expression.
    for (id, names) in [
        ("Expr.struct.field", vec![("name", "zz")]),
        ("Expr.struct.drop", vec![("names", "zz")]),
        ("Expr.struct.rename_fields", vec![("names", "p")]),
    ] {
        let verdict = offer(
            entry(id),
            &after_a_struct(),
            &Chosen::default().with_names(&names),
        );
        assert!(
            matches!(allowed(&verdict).can_end(), Ending::NotKnown(_)),
            "{id}: {verdict:?}"
        );
    }
}

#[test]
fn the_same_calls_on_a_struct_whose_fields_are_known_are_decided() {
    let fields = xy();
    let drop = offer(
        entry("Expr.struct.drop"),
        &after_a_struct(),
        &Chosen::default()
            .following_fields(Some(&fields))
            .with_names(&[("names", "x")]),
    );
    assert!(
        matches!(allowed(&drop).can_end(), Ending::Allowed),
        "{drop:?}"
    );
    let read = offer(
        entry("Expr.struct.field"),
        &after_a_struct(),
        &Chosen::default()
            .following_fields(Some(&fields))
            .with_names(&[("name", "y")]),
    );
    assert!(
        matches!(allowed(&read).can_end(), Ending::Allowed),
        "{read:?}"
    );
    let none = offer(
        entry("Expr.struct.field"),
        &after_a_struct(),
        &Chosen::default()
            .following_fields(Some(&fields))
            .with_names(&[("name", "zz")]),
    );
    assert!(none.refusal().is_some(), "{none:?}");
}

#[test]
fn a_struct_that_keeps_its_unknown_fields_is_not_made_undecided_by_a_call_that_names_no_field() {
    // `is_null` and `value_counts` read no name, so what they say does not wait for the fields.
    for id in ["Expr.is_null", "Expr.value_counts"] {
        let verdict = offer(entry(id), &after_a_struct(), &Chosen::default());
        assert!(
            matches!(allowed(&verdict).can_end(), Ending::Allowed),
            "{id}: {verdict:?}"
        );
    }
}

#[test]
fn a_struct_made_of_the_other_tables_columns_may_be_the_key_of_that_table() {
    // `polars.struct(ra)` is a struct of a field named `ra`, and the key it is matched with is the
    // dtype it has, as the key `a` is where the struct reads the left table's `a`.
    let inputs = [StructArgument::new(
        Some("ra"),
        Some(Representative::Int64),
        None,
    )];
    for outer in [Outer::JoinLeft, Outer::JoinRight] {
        let insertion_point = InsertionPoint::new(Context::step(outer), After::Root);
        let verdict = offer(
            entry("polars.struct"),
            &insertion_point,
            &Chosen::default()
                .with_struct_arguments(&inputs)
                .giving_many(),
        );
        let allowance = verdict
            .allowance()
            .unwrap_or_else(|| panic!("{outer:?}: {verdict:?}"));
        assert!(
            matches!(allowance.can_end(), Ending::Allowed),
            "{outer:?}: {:?}",
            allowance.can_end()
        );
    }
}

fn a_struct_of(fields: &[(&str, Dtype)]) -> Fields {
    Fields::of_dtype(&Dtype::Struct(
        fields
            .iter()
            .map(|(name, dtype)| Field::new(*name, dtype.clone()))
            .collect(),
    ))
    .expect("a struct")
}

#[test]
fn a_boolean_field_may_end_a_filters_predicate_and_a_numeric_field_may_not() {
    // The tables measured a read of a numeric field, which a predicate refuses; what is read is the
    // field.
    let fields = a_struct_of(&[("s", Dtype::Boolean), ("n", Dtype::Int64)]);
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Filter),
        After::Value {
            dtype: Representative::Struct,
            result_length: ResultLength::FrameLength,
        },
    );
    let read = |name: &str| {
        let names = [("name", name)];
        offer(
            entry("Expr.struct.field"),
            &insertion_point,
            &Chosen::default()
                .following_fields(Some(&fields))
                .with_names(&names),
        )
    };
    let boolean = read("s");
    assert!(
        matches!(allowed(&boolean).can_end(), Ending::Allowed),
        "{boolean:?}"
    );
    let integer = read("n");
    assert!(
        matches!(allowed(&integer).can_end(), Ending::Refused(_)),
        "{integer:?}"
    );
}

#[test]
fn a_field_of_a_boolean_may_end_a_conditions_predicate() {
    let fields = a_struct_of(&[("s", Dtype::Boolean)]);
    let insertion_point = InsertionPoint::new(
        Context::inside(Outer::Select, Nested::ConditionPredicate),
        After::Value {
            dtype: Representative::Struct,
            result_length: ResultLength::FrameLength,
        },
    );
    let verdict = offer(
        entry("Expr.struct.field"),
        &insertion_point,
        &Chosen::default()
            .following_fields(Some(&fields))
            .with_names(&[("name", "s")]),
    );
    assert!(
        matches!(allowed(&verdict).can_end(), Ending::Allowed),
        "{verdict:?}"
    );
}

#[test]
fn a_count_given_a_name_where_the_name_of_the_values_is_not_known_cannot_say_whether_it_clashes() {
    // In a pivot's group the values are named by the column the pivot takes them from, which the
    // expression does not know, and a count named as they are is refused by Polars.
    let named = offer(
        entry("Expr.value_counts"),
        &after_a_struct(),
        &Chosen::default().with_names(&[("name", "a")]),
    );
    assert!(
        matches!(allowed(&named).can_end(), Ending::NotKnown(_)),
        "{named:?}"
    );
    // Told the name of the values, it is decided: a clash is refused and another name is not.
    let clash = offer(
        entry("Expr.value_counts"),
        &after_a_struct(),
        &Chosen::default()
            .named(Some("a"))
            .with_names(&[("name", "a")]),
    );
    assert!(clash.refusal().is_some(), "{clash:?}");
    let other = offer(
        entry("Expr.value_counts"),
        &after_a_struct(),
        &Chosen::default()
            .named(Some("a"))
            .with_names(&[("name", "n")]),
    );
    assert!(
        matches!(allowed(&other).can_end(), Ending::Allowed),
        "{other:?}"
    );
}

#[test]
fn names_given_to_an_array_of_no_known_width_are_not_judged_and_fields_are_not_made_of_them() {
    // Polars counts the names against the width of the `Array`, which the expression may not know.
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::Array(dageist_catalog::allowed::Inner::Int64),
            result_length: ResultLength::FrameLength,
        },
    );
    let verdict = offer(
        entry("Expr.arr.to_struct"),
        &insertion_point,
        &Chosen::default().with_names(&[("fields", "a")]),
    );
    let allowance = allowed(&verdict);
    assert!(
        matches!(allowance.can_end(), Ending::NotKnown(_)),
        "{verdict:?}"
    );
    assert!(allowance.fields().is_none(), "{verdict:?}");
    // Where the width is known and is the number of the names, the fields are the names.
    let known = offer(
        entry("Expr.arr.to_struct"),
        &insertion_point,
        &Chosen::default()
            .with_names(&[("fields", "a")])
            .following_width(Some(1)),
    );
    assert_eq!(
        allowed(&known).fields().map(|fields| fields.len()),
        Some(1),
        "{known:?}"
    );
}

#[test]
fn arithmetic_on_a_struct_is_refused_where_the_context_refuses_every_method() {
    // The tables say no word of arithmetic on a struct, but a context that refuses methods whatever
    // they follow refuses this one too.
    let context = Context::inside(Outer::JoinLeft, Nested::PartitionBy);
    let after = |dtype| {
        InsertionPoint::new(
            context,
            After::Value {
                dtype,
                result_length: ResultLength::FrameLength,
            },
        )
    };
    let on_an_integer = offer(
        entry("Expr.add"),
        &after(Representative::Int64),
        &Chosen::default(),
    );
    assert!(on_an_integer.refusal().is_some(), "{on_an_integer:?}");
    let on_a_struct = offer(
        entry("Expr.add"),
        &after(Representative::Struct),
        &Chosen::default(),
    );
    assert!(on_a_struct.refusal().is_some(), "{on_a_struct:?}");
}

/// What a call says it cannot tell, in the words it says it in.
fn cannot_tell(verdict: &Verdict) -> String {
    match allowed(verdict).can_end() {
        Ending::NotKnown(unknown) => unknown.to_string(),
        other => panic!("it can be told: {other:?}"),
    }
}

#[test]
fn each_struct_call_the_walk_cannot_tell_says_why_in_words_of_its_own() {
    let fields = xy();
    let none = Fields::of_dtype(&Dtype::Struct(Vec::new())).expect("a struct");
    let booleans = a_struct_of(&[("p", Dtype::Boolean), ("q", Dtype::Boolean)]);
    let select = after_a_struct();
    let key = InsertionPoint::new(
        Context::step(Outer::JoinLeft),
        After::Value {
            dtype: Representative::Struct,
            result_length: ResultLength::FrameLength,
        },
    );
    // The fields of the struct a name is read of are not known.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.struct.field"),
            &select,
            &Chosen::default().with_names(&[("name", "x")]),
        )),
        "the fields of the `Struct` are not known, so whether the method reads, drops or renames fields of it is not known"
    );
    // An unnest as a join's key.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.struct.unnest"),
            &key,
            &Chosen::default().following_fields(Some(&fields)),
        )),
        "`struct.unnest` in a join key gives a key for each field, and the number of keys of the other table is not known"
    );
    // An unnest of a struct of no field.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.struct.unnest"),
            &select,
            &Chosen::default().following_fields(Some(&none)),
        )),
        "`struct.unnest` of a `Struct` with no fields gives no expression"
    );
    // A struct of a numeric literal without an explicit dtype as a join's key.
    let open = [
        StructArgument::new(Some("literal"), Some(Representative::Float64), None)
            .literal_without_dtype_if(true),
    ];
    assert_eq!(
        cannot_tell(&offer(
            entry("polars.struct"),
            &InsertionPoint::new(Context::step(Outer::JoinLeft), After::Root),
            &Chosen::default().with_struct_arguments(&open).giving_many(),
        )),
        "an integer or float literal without an explicit dtype keeps a dynamic dtype, such as `dyn float`, in a join key, which does not match the dtype of the other table's key; give the literal an explicit dtype"
    );
    // Several columns of one field read, outside a select or a sort.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.struct.field"),
            &InsertionPoint::new(
                Context::step(Outer::PivotAggregate),
                After::Value {
                    dtype: Representative::Struct,
                    result_length: ResultLength::FrameLength,
                },
            ),
            &Chosen::default()
                .following_fields(Some(&fields))
                .with_names(&[("name", "x"), ("more_names", "y")]),
        )),
        "`struct.field` of several names gives several columns, which are one expression only in `select` or `sort`"
    );
    // An unnest of several fields beside another predicate of a filter.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.struct.unnest"),
            &InsertionPoint::new(
                Context::step(Outer::Filter),
                After::Value {
                    dtype: Representative::Struct,
                    result_length: ResultLength::FrameLength,
                },
            ),
            &Chosen::default()
                .following_fields(Some(&booleans))
                .among_others(1),
        )),
        "`struct.unnest` among the predicates of `filter` gives a predicate for each field, or no predicate"
    );
    // A struct combined with a struct whose fields differ.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.eq"),
            &select,
            &Chosen::default()
                .following_fields(Some(&fields))
                .with_arguments(&[("other", Representative::Struct)])
                .with_argument_fields(&[("other", &booleans)]),
        )),
        "`Struct`s with different fields are cast field by field to a supertype, which depends on the dtype of each field"
    );
    // A struct combined with a struct, which Polars does field by field.
    assert_eq!(
        cannot_tell(&offer(
            entry("Expr.add"),
            &select,
            &Chosen::default().with_arguments(&[("other", Representative::Struct)]),
        )),
        "arithmetic on a `Struct` is applied field by field, so its dtype depends on the dtype of each field"
    );
}

fn after(dtype: Representative) -> InsertionPoint {
    InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype,
            result_length: ResultLength::FrameLength,
        },
    )
}

/// The names and the dtypes the walk writes of the fields of what `rle` gives after
/// `insertion_point`, told what it follows.
fn rle_fields(insertion_point: &InsertionPoint, chosen: &Chosen<'_>) -> Vec<(String, String)> {
    let verdict = offer(entry("Expr.rle"), insertion_point, chosen);
    let fields = allowed(&verdict).fields().expect("rle gives a struct");
    fields
        .iter()
        .map(|field| (field.name().to_owned(), field.shown()))
        .collect()
}

fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(name, dtype)| ((*name).to_owned(), (*dtype).to_owned()))
        .collect()
}

#[test]
fn rle_gives_the_length_of_each_run_before_its_value_as_a_struct_of_the_count_the_data_decide() {
    let verdict = offer(
        entry("Expr.rle"),
        &after(Representative::Int64),
        &Chosen::default(),
    );
    let allowance = allowed(&verdict);
    assert_eq!(allowance.result_length(), ResultLength::Counted);
    assert_eq!(
        allowance.result().and_then(|result| result.class()),
        Some(Representative::Struct)
    );
    assert_eq!(
        rle_fields(&after(Representative::Int64), &Chosen::default()),
        pairs(&[("len", "UInt32"), ("value", "Int64")])
    );
    assert_eq!(
        rle_fields(&after(Representative::String), &Chosen::default()),
        pairs(&[("len", "UInt32"), ("value", "String")])
    );
}

#[test]
fn the_value_of_a_run_is_of_the_dtype_in_full_only_where_the_expression_knows_it() {
    use dageist_engine_contract::TimeUnit;
    // The value is written with the dtype in full that the expression follows of what the run is
    // made of, and with its class alone where it follows none: a time unit, a time zone and a
    // precision may be any.
    for (class, dtype, written) in [
        (
            Representative::Datetime,
            Dtype::Datetime(TimeUnit::Nanoseconds, None),
            "Datetime(ns)",
        ),
        (
            Representative::DatetimeZoned,
            Dtype::Datetime(TimeUnit::Milliseconds, Some("Asia/Tokyo".to_owned())),
            "Datetime(ms, Asia/Tokyo)",
        ),
        (
            Representative::Duration,
            Dtype::Duration(TimeUnit::Milliseconds),
            "Duration(ms)",
        ),
        (
            Representative::Decimal,
            Dtype::Decimal(38, 3),
            "Decimal(38, 3)",
        ),
    ] {
        let insertion_point = after(class);
        assert_eq!(
            rle_fields(&insertion_point, &Chosen::default()),
            pairs(&[("len", "UInt32"), ("value", &class.class_name())]),
            "{class}"
        );
        assert_eq!(
            rle_fields(
                &insertion_point,
                &Chosen::default().following_dtype(Some(&dtype))
            ),
            pairs(&[("len", "UInt32"), ("value", written)]),
            "{class}"
        );
    }
}

#[test]
fn the_value_of_a_run_is_the_struct_or_the_array_it_follows_where_the_expression_knows_it() {
    let fields = xy();
    assert_eq!(
        rle_fields(
            &after_a_struct(),
            &Chosen::default().following_fields(Some(&fields))
        ),
        pairs(&[("len", "UInt32"), ("value", "Struct(x: Int64, y: String)")])
    );
    // A struct whose fields the expression lost is no struct the walk writes.
    assert_eq!(
        rle_fields(&after_a_struct(), &Chosen::default()),
        pairs(&[("len", "UInt32"), ("value", "?")])
    );
    // An `Array` is written at the width it has.
    let array = after(Representative::Array(
        dageist_catalog::allowed::Inner::Int64,
    ));
    assert_eq!(
        rle_fields(&array, &Chosen::default().following_width(Some(3))),
        pairs(&[("len", "UInt32"), ("value", "Array(Int64, 3)")])
    );
}

fn physical_fields(fields: &Fields) -> Vec<(String, String)> {
    let verdict = offer(
        entry("Expr.to_physical"),
        &after_a_struct(),
        &Chosen::default().following_fields(Some(fields)),
    );
    allowed(&verdict)
        .fields()
        .expect("a struct")
        .iter()
        .map(|field| (field.name().to_owned(), field.shown()))
        .collect()
}

#[test]
fn a_struct_stored_physically_has_each_field_stored_as_polars_stores_it() {
    use dageist_engine_contract::TimeUnit;
    let fields = Fields::of_dtype(&Dtype::Struct(vec![
        Field::new("d", Dtype::Date),
        Field::new(
            "m",
            Dtype::Datetime(TimeUnit::Milliseconds, Some("UTC".to_owned())),
        ),
        Field::new("l", Dtype::Duration(TimeUnit::Nanoseconds)),
        Field::new("t", Dtype::Time),
        Field::new("c", Dtype::Decimal(10, 2)),
        Field::new("i", Dtype::Int8),
        Field::new("s", Dtype::String),
        Field::new("b", Dtype::Boolean),
        Field::new("x", Dtype::Float32),
        Field::new("n", Dtype::Null),
    ]))
    .expect("a struct");
    assert_eq!(
        physical_fields(&fields),
        pairs(&[
            ("d", "Int32"),
            ("m", "Int64"),
            ("l", "Int64"),
            ("t", "Int64"),
            ("c", "Int128"),
            ("i", "Int8"),
            ("s", "String"),
            ("b", "Boolean"),
            ("x", "Float32"),
            ("n", "Null"),
        ])
    );
}

#[test]
fn a_struct_stored_physically_stores_what_it_holds_inside_a_list_an_array_and_a_struct() {
    let fields = Fields::of_dtype(&Dtype::Struct(vec![
        Field::new("l", Dtype::List(Box::new(Dtype::Date))),
        Field::new("a", Dtype::Array(Box::new(Dtype::Date), 2)),
        Field::new(
            "s",
            Dtype::Struct(vec![
                Field::new("d", Dtype::Date),
                Field::new("l", Dtype::List(Box::new(Dtype::Int8))),
            ]),
        ),
    ]))
    .expect("a struct");
    assert_eq!(
        physical_fields(&fields),
        pairs(&[
            ("l", "List(Int32)"),
            ("a", "Array(Int32, 2)"),
            ("s", "Struct(d: Int32, l: List(Int8))"),
        ])
    );
}

#[test]
fn a_struct_stored_physically_holds_the_codes_of_a_categorical_field_and_says_no_other() {
    let fields = Fields::of_dtype(&Dtype::Struct(vec![
        Field::new("d", Dtype::Date),
        Field::new("c", Dtype::Categorical(Categories::global())),
        Field::new(
            "e",
            Dtype::Enum(EnumCategories::listed_of(vec!["a".to_owned()])),
        ),
        Field::new(
            "o",
            Dtype::Unclassified {
                name: "Object".to_owned(),
                display: "object".to_owned(),
            },
        ),
        Field::new("b", Dtype::Binary),
    ]))
    .expect("a struct");
    let stored = physical_fields(&fields);
    assert_eq!(stored[0], ("d".to_owned(), "Int32".to_owned()));
    assert_eq!(stored[1], ("c".to_owned(), "UInt32".to_owned()));
    assert_eq!(stored[2], ("e".to_owned(), "UInt8".to_owned()));
    assert_eq!(stored[3], ("o".to_owned(), "?".to_owned()));
    assert_eq!(stored[4], ("b".to_owned(), "Binary".to_owned()));
    // A struct whose fields the expression lost is stored as a struct whose fields it does not say.
    let verdict = offer(
        entry("Expr.to_physical"),
        &after_a_struct(),
        &Chosen::default(),
    );
    assert!(allowed(&verdict).fields().is_none(), "{verdict:?}");
}

#[test]
fn an_unnest_among_the_predicates_of_a_filter_is_refused_for_the_first_field_that_is_no_boolean() {
    let fields = a_struct_of(&[
        ("p", Dtype::Boolean),
        ("x", Dtype::Float64),
        ("y", Dtype::String),
    ]);
    let verdict = offer(
        entry("Expr.struct.unnest"),
        &InsertionPoint::new(
            Context::step(Outer::Filter),
            After::Value {
                dtype: Representative::Struct,
                result_length: ResultLength::FrameLength,
            },
        ),
        &Chosen::default()
            .following_fields(Some(&fields))
            .among_others(1),
    );
    let refusal = verdict.refusal().expect("a field that is no Boolean");
    assert_eq!(
        refusal.source(),
        RefusalSource::Rule(Rule::FilterPredicateIsBoolean)
    );
    // The field is named with its dtype, which is the dtype of a predicate and not of the
    // expression.
    assert_eq!(
        dageist_catalog::allowed::reason_parts(refusal).detail(),
        Some("field `x` is `Float64`")
    );
}

#[test]
fn a_struct_given_as_an_exponent_is_named_by_its_dtype_where_every_field_is_known_and_by_its_class_where_not()
 {
    let insertion_point = InsertionPoint::new(
        Context::step(Outer::Select),
        After::Value {
            dtype: Representative::Int64,
            result_length: ResultLength::FrameLength,
        },
    );
    let clause = |fields: &Fields| {
        let arguments = [("exponent", Representative::Struct)];
        let held = [("exponent", fields)];
        let verdict = offer(
            entry("Expr.pow"),
            &insertion_point,
            &Chosen::default()
                .with_arguments(&arguments)
                .with_argument_fields(&held),
        );
        let refusal = verdict.refusal().expect("a struct is no exponent");
        assert_eq!(
            refusal.source(),
            RefusalSource::Rule(Rule::StructArithmeticNeedsNumbers)
        );
        dageist_catalog::allowed::reason_parts(refusal)
            .detail()
            .map(str::to_owned)
    };
    assert_eq!(
        clause(&a_struct_of(&[("a", Dtype::Int64), ("b", Dtype::String)])).as_deref(),
        Some("`exponent` `Struct(a: Int64, b: String)`")
    );
    // A field of no known dtype: the dtype of the struct is not given.
    let one_unknown = Fields::new(vec![
        crate::allowed::Field::of_dtype("a", &Dtype::Int64),
        crate::allowed::Field::of_class("b", None),
    ])
    .expect("two fields");
    assert_eq!(clause(&one_unknown).as_deref(), Some("`exponent` `Struct`"));
    // No field at all.
    assert_eq!(
        clause(&Fields::new(Vec::new()).expect("no field")).as_deref(),
        Some("`exponent` `Struct`")
    );
}

#[test]
fn json_encode_is_not_offered_after_a_struct_that_holds_binary() {
    let binary = Dtype::Binary;
    let after = |fields: Option<&Fields>| {
        offer(
            entry("Expr.struct.json_encode"),
            &after_a_struct(),
            &Chosen::default().following_fields(fields),
        )
    };
    let held = Fields::of_dtype(&Dtype::Struct(vec![
        Field::new("x", Dtype::Int64),
        Field::new("y", Dtype::List(Box::new(binary))),
    ]))
    .expect("a struct");
    let verdict = after(Some(&held));
    let Verdict::Refused(refusal) = &verdict else {
        panic!("refused: {verdict:?}");
    };
    let RefusalSource::Rule(rule) = refusal.source() else {
        panic!("a rule refuses it: {refusal:?}");
    };
    assert_eq!(rule.name(), "json-encode-takes-no-binary");
    allowed(&after(Some(&xy())));
    allowed(&after(None));
}

#[test]
fn a_method_given_a_struct_of_a_field_of_which_nothing_is_known_cannot_say_what_it_gives() {
    let of = |field| Fields::new(vec![field]).expect("one name");
    let ending = |fields: &Fields| {
        let argument_fields = [("value", fields)];
        let verdict = offer(
            entry("Expr.fill_null"),
            &after_a_struct(),
            &Chosen::default()
                .following_fields(Some(fields))
                .with_arguments(&[("value", Representative::Struct)])
                .with_argument_fields(&argument_fields),
        );
        allowed(&verdict).can_end().clone()
    };
    let nothing = of(crate::allowed::Field::of_class("x", None));
    assert_eq!(
        ending(&nothing),
        Ending::NotKnown(Unknown::SupertypeOfStructsWithOtherFields)
    );
    let in_full = of(crate::allowed::Field::of_dtype("x", &Dtype::Int64));
    assert_eq!(ending(&in_full), Ending::Allowed);
}
