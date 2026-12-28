//! Dtypes as a document spells them, with neutral expected values.

mod dtypes {
    use dageist_engine_contract::{
        CategoricalPhysical, Categories, DocumentDtype, Dtype, DtypeError, EnumCategories, Field,
        TimeUnit, TimeZonePolicy,
    };

    /// A spelling read under validation, the default policy.
    fn read(spelling: &str) -> Result<DocumentDtype, DtypeError> {
        DocumentDtype::parse(spelling, TimeZonePolicy::Validate)
    }

    /// Each spelling with the dtype it names. The spellings are the strings Python
    /// Polars prints for the dtype, such as `Datetime(time_unit='us', time_zone=None)`.
    fn spellings() -> Vec<(&'static str, Dtype)> {
        vec![
            ("Int8", Dtype::Int8),
            ("Int16", Dtype::Int16),
            ("Int32", Dtype::Int32),
            ("Int64", Dtype::Int64),
            ("Int128", Dtype::Int128),
            ("UInt8", Dtype::UInt8),
            ("UInt16", Dtype::UInt16),
            ("UInt32", Dtype::UInt32),
            ("UInt64", Dtype::UInt64),
            ("UInt128", Dtype::UInt128),
            ("Float16", Dtype::Float16),
            ("Float32", Dtype::Float32),
            ("Float64", Dtype::Float64),
            ("String", Dtype::String),
            ("Binary", Dtype::Binary),
            ("List(Binary)", Dtype::List(Box::new(Dtype::Binary))),
            ("Categorical", Dtype::Categorical(Categories::global())),
            (
                "List(Enum(categories=['a', 'b']))",
                Dtype::List(Box::new(Dtype::Enum(EnumCategories::listed_of(vec![
                    "a".to_owned(),
                    "b".to_owned(),
                ])))),
            ),
            ("Boolean", Dtype::Boolean),
            ("Date", Dtype::Date),
            ("Time", Dtype::Time),
            ("Null", Dtype::Null),
            (
                "Datetime(time_unit='us', time_zone=None)",
                Dtype::Datetime(TimeUnit::Microseconds, None),
            ),
            (
                "Datetime(time_unit='ms', time_zone=None)",
                Dtype::Datetime(TimeUnit::Milliseconds, None),
            ),
            (
                "Datetime(time_unit='ns', time_zone='UTC')",
                Dtype::Datetime(TimeUnit::Nanoseconds, Some("UTC".to_owned())),
            ),
            (
                "Datetime(time_unit='us', time_zone='Europe/Paris')",
                Dtype::Datetime(TimeUnit::Microseconds, Some("Europe/Paris".to_owned())),
            ),
            (
                "Duration(time_unit='us')",
                Dtype::Duration(TimeUnit::Microseconds),
            ),
            (
                "Duration(time_unit='ns')",
                Dtype::Duration(TimeUnit::Nanoseconds),
            ),
            ("List(Int64)", Dtype::List(Box::new(Dtype::Int64))),
            (
                "List(List(String))",
                Dtype::List(Box::new(Dtype::List(Box::new(Dtype::String)))),
            ),
            (
                "List(Datetime(time_unit='ms', time_zone=None))",
                Dtype::List(Box::new(Dtype::Datetime(TimeUnit::Milliseconds, None))),
            ),
        ]
    }

    #[test]
    fn every_spelling_reads_as_its_dtype_and_writes_back_as_itself() {
        for (spelling, dtype) in spellings() {
            for policy in [TimeZonePolicy::Validate, TimeZonePolicy::Bypass] {
                let read = DocumentDtype::parse(spelling, policy)
                    .unwrap_or_else(|error| panic!("{spelling}: {error}"));
                assert_eq!(read.as_dtype(), &dtype, "{spelling}");
                assert_eq!(read.to_string(), spelling);
                assert!(!read.has_unchecked_time_zone(), "{spelling}");
                let made =
                    DocumentDtype::new(dtype.clone(), policy).expect("a dtype of the document");
                assert_eq!(made, read, "{spelling}");
                assert_eq!(made.into_dtype(), dtype);
            }
        }
    }

    #[test]
    fn a_spelling_that_is_not_exactly_one_of_those_is_refused() {
        for spelling in [
            "",
            "int64",
            "Int65",
            "Utf8",
            " Int64",
            "Int64 ",
            "Datetime",
            "Datetime(time_unit='us')",
            "Datetime(time_unit='us',time_zone=None)",
            "Datetime(time_unit='s', time_zone=None)",
            "Datetime(time_unit=\"us\", time_zone=None)",
            "Datetime(time_unit='us', time_zone=UTC)",
            "Datetime(time_unit='us', time_zone='')",
            "Duration",
            "Duration(time_unit='s')",
            "List",
            "List()",
            "List(Nope)",
            "List(Int64",
            "Struct",
        ] {
            assert!(
                read(spelling).is_err()
                    && DocumentDtype::parse(spelling, TimeZonePolicy::Bypass).is_err(),
                "{spelling:?} was read"
            );
        }
    }

    #[test]
    fn an_unknown_time_zone_is_refused_with_polars_reason() {
        let error =
            read("Datetime(time_unit='us', time_zone='Nowhere/City')").expect_err("not a zone");
        let DtypeError::TimeZone { zone, source } = error else {
            panic!("not a time zone error: {error:?}");
        };
        assert_eq!(zone, "Nowhere/City");
        assert_eq!(
            source.to_string(),
            concat!(
                "unable to parse time zone: 'Nowhere/City'. Please check the Time Zone Database for a list of available time zones.",
                "\n\nHint: did you mean 'Asia/Chita' instead?",
                "\n\nIf you would like to forcibly disable timezone validation, set POLARS_IGNORE_TIMEZONE_PARSE_ERROR=1.",
            )
        );
    }

    #[test]
    fn authored_dtypes_retain_unchecked_timezones_with_bypass() {
        let bypass = TimeZonePolicy::Bypass;
        let written = "Datetime(time_unit='us', time_zone='Nowhere/City')";
        for depth in [0, 1, 32] {
            let spelling = nested_lists(depth, written);
            let expected = (0..depth).fold(
                Dtype::Datetime(TimeUnit::Microseconds, Some("Nowhere/City".to_owned())),
                |inner, _| Dtype::List(Box::new(inner)),
            );
            let authored =
                DocumentDtype::parse(&spelling, bypass).expect("bypass accepts the zone");
            assert!(authored.has_unchecked_time_zone(), "{spelling}");
            assert_eq!(authored.as_dtype(), &expected);
            assert_eq!(authored.to_string(), spelling);

            let made =
                DocumentDtype::new(expected.clone(), bypass).expect("bypass accepts the dtype");
            assert!(made.has_unchecked_time_zone(), "{spelling}");
            assert_eq!(made, authored);

            // Validation, the other policy, refuses the same string and the same dtype.
            assert!(
                matches!(read(&spelling), Err(DtypeError::TimeZone { .. })),
                "{spelling}"
            );
            assert!(
                matches!(
                    DocumentDtype::new(expected, TimeZonePolicy::Validate),
                    Err(DtypeError::TimeZone { .. })
                ),
                "{spelling}"
            );
        }

        for zone in ["None", "'Europe/Paris'", "'*'"] {
            let spelling = nested_lists(2, &format!("Datetime(time_unit='us', time_zone={zone})"));
            let authored = DocumentDtype::parse(&spelling, bypass).expect("recognized timezone");
            assert!(!authored.has_unchecked_time_zone(), "{spelling}");
        }
        let noncanonical = "Datetime(time_unit='us', time_zone='utc')";
        assert!(matches!(
            DocumentDtype::parse(noncanonical, bypass),
            Err(DtypeError::ZoneNotCanonical { canonical, .. }) if canonical == "UTC"
        ));
    }

    #[test]
    fn a_dtype_the_document_cannot_hold_is_refused() {
        let named = Dtype::Categorical(Categories::new("n", "", CategoricalPhysical::UInt32));
        let unlisted = Dtype::Enum(EnumCategories::unlisted(2, [0; 32]));
        for dtype in [
            named.clone(),
            Dtype::List(Box::new(named)),
            unlisted,
            Dtype::Struct(vec![Field::new("a", Dtype::Int64)]),
        ] {
            assert!(
                matches!(DocumentDtype::new(dtype.clone(), TimeZonePolicy::Validate), Err(DtypeError::Unsupported(refused)) if refused == dtype),
                "{dtype} was accepted"
            );
        }
    }

    fn nested_lists(depth: usize, inner: &str) -> String {
        format!("{}{inner}{}", "List(".repeat(depth), ")".repeat(depth))
    }

    #[test]
    fn lists_nest_up_to_thirty_two_deep_and_no_deeper() {
        let allowed = nested_lists(32, "Int64");
        let dtype = read(&allowed).expect("thirty-two lists");
        assert_eq!(dtype.to_string(), allowed);

        let beyond = nested_lists(33, "Int64");
        assert!(matches!(read(&beyond), Err(DtypeError::Unknown(_))));
    }

    #[test]
    fn a_hostile_dtype_string_is_refused_without_exhausting_the_stack() {
        let hostile = nested_lists(200_000, "Int64");
        assert!(matches!(read(&hostile), Err(DtypeError::Unknown(_))));
    }

    #[test]
    fn the_dtypes_a_list_offers_are_each_dtype_of_a_document_and_read_back_as_themselves() {
        let listed: Vec<String> = DocumentDtype::listed()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            listed,
            [
                "Boolean",
                "Date",
                "Time",
                "Datetime(time_unit='us', time_zone=None)",
                "Duration(time_unit='us')",
                "Null",
                "String",
                "Binary",
                "Categorical",
                "Float16",
                "Float32",
                "Float64",
                "Int8",
                "Int16",
                "Int32",
                "Int64",
                "Int128",
                "UInt8",
                "UInt16",
                "UInt32",
                "UInt64",
                "UInt128",
                "List(String)",
            ]
        );
        for name in &listed {
            assert_eq!(read(name).expect("it reads").to_string(), *name);
        }
        // Every spelling the document reads is of a dtype that the list offers.
        let head = |spelling: &str| spelling.split('(').next().unwrap_or_default().to_owned();
        let offered: Vec<String> = listed.iter().map(|name| head(name)).collect();
        for (spelling, _) in spellings() {
            assert!(offered.contains(&head(spelling)), "{spelling}");
        }
    }
}
