//! The parameters with a role of their own beside the value their method follows,
//! as Polars' documentation describes the methods: the other side of arithmetic
//! and of a comparison, the value `shift` fills with, the rows it counts and the characters a
//! method of the `str` namespace counts, and the quantile a quantile method reads.

use crate as catalog;
use crate::Role;

#[test]
fn only_the_operands_the_fill_the_row_count_the_power_the_divisors_and_the_share_have_a_role() {
    let mut found: Vec<(&str, &str, Role)> = catalog::entries()
        .iter()
        .flat_map(|entry| {
            entry
                .parameters()
                .iter()
                .map(move |parameter| (entry.id().as_str(), parameter.name(), parameter.role()))
        })
        .filter(|(_, _, role)| *role != Role::Plain)
        .collect();
    found.sort_by_key(|(entry, parameter, _)| (*entry, *parameter));
    assert_eq!(
        found,
        [
            ("Expr.add", "other", Role::Operand),
            ("Expr.and_", "others", Role::Operand),
            ("Expr.append", "other", Role::Operand),
            ("Expr.approx_quantile", "quantile", Role::Share),
            ("Expr.arr.contains", "item", Role::Member),
            ("Expr.arr.count_matches", "element", Role::Element),
            ("Expr.arr.dot", "other", Role::Peer),
            ("Expr.arr.get", "index", Role::Count),
            ("Expr.arr.head", "n", Role::Count),
            ("Expr.arr.shift", "n", Role::Count),
            ("Expr.arr.slice", "length", Role::Count),
            ("Expr.arr.slice", "offset", Role::Count),
            ("Expr.arr.tail", "n", Role::Count),
            ("Expr.bin.get", "index", Role::Count),
            ("Expr.bin.head", "n", Role::Count),
            ("Expr.bin.slice", "length", Role::Length),
            ("Expr.bin.slice", "offset", Role::Count),
            ("Expr.bin.tail", "n", Role::Count),
            ("Expr.bottom_k", "k", Role::Count),
            ("Expr.bottom_k_by", "k", Role::Count),
            ("Expr.clip", "lower_bound", Role::Bound),
            ("Expr.clip", "upper_bound", Role::Bound),
            ("Expr.diff", "n", Role::Count),
            ("Expr.dot", "other", Role::Operand),
            ("Expr.dt.add_business_days", "n", Role::Count),
            ("Expr.eq", "other", Role::Operand),
            ("Expr.eq_missing", "other", Role::Operand),
            ("Expr.extend_constant", "n", Role::Count),
            ("Expr.extend_constant", "value", Role::Filler),
            ("Expr.fill_nan", "value", Role::Filler),
            ("Expr.fill_null", "value", Role::Filler),
            ("Expr.floordiv", "other", Role::RoundedDivisor),
            ("Expr.ge", "other", Role::Operand),
            ("Expr.get", "index", Role::Count),
            ("Expr.gt", "other", Role::Operand),
            ("Expr.head", "n", Role::Count),
            ("Expr.index_of", "element", Role::Filler),
            ("Expr.is_between", "lower_bound", Role::Operand),
            ("Expr.is_between", "upper_bound", Role::Operand),
            ("Expr.is_close", "other", Role::Operand),
            ("Expr.le", "other", Role::Operand),
            ("Expr.limit", "n", Role::Count),
            ("Expr.list.concat", "other", Role::Peer),
            ("Expr.list.contains", "item", Role::Member),
            ("Expr.list.count_matches", "element", Role::Element),
            ("Expr.list.gather_every", "n", Role::Count),
            ("Expr.list.gather_every", "offset", Role::Count),
            ("Expr.list.get", "index", Role::Count),
            ("Expr.list.head", "n", Role::Count),
            ("Expr.list.sample", "fraction", Role::Share),
            ("Expr.list.sample", "n", Role::Count),
            ("Expr.list.set_difference", "other", Role::Peer),
            ("Expr.list.set_intersection", "other", Role::Peer),
            ("Expr.list.set_symmetric_difference", "other", Role::Peer),
            ("Expr.list.set_union", "other", Role::Peer),
            ("Expr.list.shift", "n", Role::Count),
            ("Expr.list.slice", "length", Role::Count),
            ("Expr.list.slice", "offset", Role::Count),
            ("Expr.list.tail", "n", Role::Count),
            ("Expr.log", "base", Role::Base),
            ("Expr.lt", "other", Role::Operand),
            ("Expr.mod", "other", Role::Operand),
            ("Expr.mul", "other", Role::Operand),
            ("Expr.ne", "other", Role::Operand),
            ("Expr.ne_missing", "other", Role::Operand),
            ("Expr.or_", "others", Role::Operand),
            ("Expr.pct_change", "n", Role::Count),
            ("Expr.pow", "exponent", Role::Exponent),
            ("Expr.quantile", "quantile", Role::Share),
            ("Expr.repeat_by", "by", Role::Count),
            ("Expr.replace", "new", Role::Bound),
            ("Expr.replace", "old", Role::Bound),
            ("Expr.replace_strict", "old", Role::Bound),
            ("Expr.sample", "fraction", Role::Share),
            ("Expr.sample", "n", Role::Count),
            ("Expr.shift", "fill_value", Role::Filler),
            ("Expr.shift", "n", Role::Count),
            ("Expr.slice", "length", Role::Count),
            ("Expr.slice", "offset", Role::Count),
            ("Expr.str.head", "n", Role::Count),
            ("Expr.str.pad_end", "length", Role::Length),
            ("Expr.str.pad_start", "length", Role::Length),
            ("Expr.str.slice", "length", Role::Length),
            ("Expr.str.slice", "offset", Role::Count),
            ("Expr.str.tail", "n", Role::Count),
            ("Expr.str.zfill", "length", Role::Length),
            ("Expr.sub", "other", Role::Operand),
            ("Expr.tail", "n", Role::Count),
            ("Expr.top_k", "k", Role::Count),
            ("Expr.top_k_by", "k", Role::Count),
            ("Expr.truediv", "other", Role::Divisor),
            ("Expr.truncdiv", "other", Role::RoundedDivisor),
            ("Expr.x_log_y", "y", Role::Operand),
            ("Expr.xor", "other", Role::Operand),
            ("LazyFrame.fill_null", "value", Role::Filler),
            ("LazyFrame.quantile", "quantile", Role::Share),
            ("LazyFrame.shift", "fill_value", Role::Filler),
            ("LazyFrame.shift", "n", Role::Count),
        ]
    );
}

#[test]
fn a_parameter_that_holds_a_scalar_for_each_item_of_another_is_a_boolean_or_a_choice() {
    // The step editor draws such a parameter as a control at the end of the row of each item,
    // which has room for a Boolean or a choice and for no list of its own, and says that it does
    // not draw another argument kind. This keeps that unreachable: a parameter of another argument
    // kind with this shape is to be drawn before it is added.
    let mut per_item = Vec::new();
    for entry in catalog::entries() {
        for parameter in entry.parameters() {
            if matches!(parameter.shape(), catalog::Shape::PerItem(_)) {
                assert!(
                    matches!(
                        parameter.kind(),
                        catalog::Kind::Boolean | catalog::Kind::Choice(_)
                    ),
                    "{} {}: {:?}",
                    entry.id().as_str(),
                    parameter.name(),
                    parameter.kind()
                );
                per_item.push((entry.id().as_str(), parameter.name()));
            }
        }
    }
    per_item.sort_unstable();
    assert_eq!(
        per_item,
        [
            ("Expr.bottom_k_by", "reverse"),
            ("Expr.sort_by", "descending"),
            ("Expr.sort_by", "nulls_last"),
            ("Expr.top_k_by", "reverse"),
            ("LazyFrame.bottom_k", "reverse"),
            ("LazyFrame.set_sorted", "descending"),
            ("LazyFrame.set_sorted", "nulls_last"),
            ("LazyFrame.sort", "descending"),
            ("LazyFrame.sort", "nulls_last"),
            ("LazyFrame.top_k", "reverse"),
            ("polars.arg_sort_by", "descending"),
            ("polars.arg_sort_by", "nulls_last")
        ]
    );
}

#[test]
fn a_parameter_that_is_needed_without_being_required_is_one_of_which_a_step_gives_at_least_one() {
    // A step always gives at least one of a starred parameter that Python takes none of, as
    // `and_` and `or_`, and of the two bounds of `clip`, which are the expression they follow
    // without one. `fill_null` is refused without a value or a strategy, which is given in place
    // of it, a replacement without what it replaces by: Python's `new` is `NO_DEFAULT` only
    // for a mapping, which the catalogue does not hold, and so is the `replace_with` of
    // `str.replace_many`, and the `filter` of an expression, which
    // Python refuses without a predicate or a constraint, and `polars.struct`, which Python
    // refuses without a field, as the horizontal functions do without an expression. An
    // exponentially weighted method over the rows is given the centre of mass where no other way
    // of giving its decay is: Python refuses it with none. `reinterpret` is given `signed`, a
    // Boolean, or the `dtype` that is given in its place: Python refuses it with neither and with
    // both. The mark has no effect on any other parameter.
    let mut marked = Vec::new();
    for entry in catalog::entries() {
        for parameter in entry.parameters() {
            let required = parameter.default() == catalog::ParameterDefault::Required;
            if parameter.is_needed() && !required {
                marked.push((entry.id().as_str(), parameter.name()));
            }
        }
    }
    assert_eq!(
        marked,
        [
            ("Expr.and_", "others"),
            ("Expr.clip", "lower_bound"),
            ("Expr.clip", "upper_bound"),
            ("Expr.ewm_mean", "com"),
            ("Expr.ewm_std", "com"),
            ("Expr.ewm_sum", "com"),
            ("Expr.ewm_var", "com"),
            ("Expr.fill_null", "value"),
            ("Expr.filter", "predicates"),
            ("Expr.or_", "others"),
            ("Expr.reinterpret", "signed"),
            ("Expr.replace", "new"),
            ("Expr.replace_strict", "new"),
            ("Expr.str.replace_many", "replace_with"),
            ("LazyFrame.fill_null", "value"),
            ("polars.all_horizontal", "exprs"),
            ("polars.any_horizontal", "exprs"),
            ("polars.cum_sum_horizontal", "exprs"),
            ("polars.max_horizontal", "exprs"),
            ("polars.mean_horizontal", "exprs"),
            ("polars.min_horizontal", "exprs"),
            ("polars.struct", "exprs"),
            ("polars.sum_horizontal", "exprs")
        ]
    );
}

#[test]
fn the_share_of_a_quantile_takes_numeric_dtypes_only() {
    // Polars takes a string or a `Datetime` as the quantile it writes in a select and refuses it
    // where a window or a pivot's aggregate evaluates the values of a group, so the editor offers
    // numeric values.
    for id in ["Expr.quantile", "Expr.approx_quantile"] {
        let entry = catalog::entry(id).expect("an entry");
        let share = entry
            .parameters()
            .iter()
            .find(|parameter| parameter.name() == "quantile")
            .expect("the share");
        assert_eq!(
            share.kind(),
            catalog::Kind::Expression(&[catalog::Dtypes::Numeric]),
            "{id}"
        );
    }
}

#[test]
fn only_the_parameters_polars_reads_as_a_scalar_say_how_they_must_be_given_it() {
    // Python Polars 2.2.0, in a select: `shift`'s count and fill, `diff`'s count, a percentage
    // change's count, a quantile's and an approximate quantile's share, `top_k`'s and
    // `bottom_k`'s count and the offset and the length of `slice` refuse the rows, a count of
    // values and the one value that `head` took of a scalar, with "must be a scalar value",
    // and so do the patterns of `contains_any` and of `replace_many` and what the latter
    // replaces them by, which refuse a list for each row. A count of values that `head` takes
    // takes any of them. Every expression a range or a repeat takes is taken as a scalar, and
    // refuses the rows, a count and the value that `head` took of a scalar alike, with "non-scalar
    // start passed" or "must be a scalar value".
    let mut found: Vec<(&str, &str, catalog::ScalarForm)> = catalog::entries()
        .iter()
        .flat_map(|entry| {
            entry.parameters().iter().filter_map(move |parameter| {
                parameter
                    .scalar_form()
                    .map(|how| (entry.id().as_str(), parameter.name(), how))
            })
        })
        .collect();
    found.sort_by_key(|(entry, parameter, _)| (*entry, *parameter));
    assert_eq!(
        found,
        [
            (
                "Expr.approx_quantile",
                "quantile",
                catalog::ScalarForm::Scalar
            ),
            (
                "Expr.arr.count_matches",
                "element",
                catalog::ScalarForm::Scalar
            ),
            ("Expr.bottom_k", "k", catalog::ScalarForm::Scalar),
            ("Expr.bottom_k_by", "k", catalog::ScalarForm::Scalar),
            ("Expr.diff", "n", catalog::ScalarForm::Scalar),
            ("Expr.extend_constant", "n", catalog::ScalarForm::Scalar),
            ("Expr.extend_constant", "value", catalog::ScalarForm::Scalar),
            ("Expr.get", "index", catalog::ScalarForm::Scalar),
            ("Expr.index_of", "element", catalog::ScalarForm::Scalar),
            (
                "Expr.list.count_matches",
                "element",
                catalog::ScalarForm::Scalar
            ),
            ("Expr.pct_change", "n", catalog::ScalarForm::Scalar),
            ("Expr.quantile", "quantile", catalog::ScalarForm::Scalar),
            ("Expr.sample", "fraction", catalog::ScalarForm::Scalar),
            ("Expr.sample", "n", catalog::ScalarForm::Scalar),
            ("Expr.shift", "fill_value", catalog::ScalarForm::Scalar),
            ("Expr.shift", "n", catalog::ScalarForm::Scalar),
            ("Expr.slice", "length", catalog::ScalarForm::Scalar),
            ("Expr.slice", "offset", catalog::ScalarForm::Scalar),
            (
                "Expr.str.contains_any",
                "patterns",
                catalog::ScalarForm::Scalar
            ),
            (
                "Expr.str.replace_many",
                "patterns",
                catalog::ScalarForm::Scalar
            ),
            (
                "Expr.str.replace_many",
                "replace_with",
                catalog::ScalarForm::Scalar
            ),
            ("Expr.top_k", "k", catalog::ScalarForm::Scalar),
            ("Expr.top_k_by", "k", catalog::ScalarForm::Scalar),
            (
                "LazyFrame.quantile",
                "quantile",
                catalog::ScalarForm::Scalar
            ),
            ("LazyFrame.shift", "fill_value", catalog::ScalarForm::Scalar),
            ("LazyFrame.shift", "n", catalog::ScalarForm::Scalar),
            ("polars.date_range", "end", catalog::ScalarForm::Scalar),
            ("polars.date_range", "start", catalog::ScalarForm::Scalar),
            ("polars.datetime_range", "end", catalog::ScalarForm::Scalar),
            (
                "polars.datetime_range",
                "start",
                catalog::ScalarForm::Scalar
            ),
            ("polars.int_range", "end", catalog::ScalarForm::Scalar),
            ("polars.int_range", "start", catalog::ScalarForm::Scalar),
            ("polars.linear_space", "end", catalog::ScalarForm::Scalar),
            (
                "polars.linear_space",
                "num_samples",
                catalog::ScalarForm::Scalar
            ),
            ("polars.linear_space", "start", catalog::ScalarForm::Scalar),
            ("polars.ones", "n", catalog::ScalarForm::Scalar),
            ("polars.repeat", "n", catalog::ScalarForm::Scalar),
            ("polars.repeat", "value", catalog::ScalarForm::Scalar),
            ("polars.time_range", "end", catalog::ScalarForm::Scalar),
            ("polars.time_range", "start", catalog::ScalarForm::Scalar),
            ("polars.zeros", "n", catalog::ScalarForm::Scalar),
        ]
    );
}

#[test]
fn a_numeric_literal_is_neither_adapted_nor_kept_beside_the_peer_of_a_list_method() {
    use crate::allowed::{LiteralWithoutDtype, operand_adapts, receiver_beside};

    // Polars gives a numeric literal the dtype of the other operand of a list method only where
    // the two are combined as lists: the tables cannot say what it becomes beside a peer, so the
    // walk keeps it open and leaves the call to the rules and the data.
    let mut peers = 0;
    for entry in catalog::entries() {
        for parameter in entry.parameters() {
            if parameter.role() != Role::Peer {
                continue;
            }
            peers += 1;
            let id = entry.id().as_str();
            for literal in [
                LiteralWithoutDtype::integer(1),
                LiteralWithoutDtype::float(),
            ] {
                assert_eq!(
                    receiver_beside(entry, parameter.name(), literal),
                    None,
                    "{id}"
                );
            }
            assert!(!operand_adapts(entry, parameter.name()), "{id}");
        }
    }
    assert_eq!(peers, 6, "the four sets, concat and arr.dot");
}
