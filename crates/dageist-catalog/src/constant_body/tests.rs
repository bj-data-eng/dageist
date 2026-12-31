//! The bodies that the judge takes for constant and the ones near them that it does not, as Polars
//! 2.2.0 evaluates each in `list.agg`: a constant body gives one value for each element there and
//! not one for each sub-list. The judge also takes for constant some bodies that Polars evaluates
//! right, where the structure does not say so.

use super::may_be_constant;
use dageist_engine_contract::{
    Call, DocumentDtype, Dtype, Expression, NamedArgument, Root, TimeUnit, TimeZonePolicy, Value,
};

fn call(entry: &'static str, arguments: Vec<(&str, Value)>) -> Call {
    let given = arguments
        .into_iter()
        .map(|(name, value)| NamedArgument::new(name, value))
        .collect();
    Call::from_parts(entry, given)
}

fn root(entry: &'static str, arguments: Vec<(&str, Value)>) -> Expression {
    Expression::from_parts(Root::Call(call(entry, arguments)), Vec::new())
}

fn then(expression: Expression, entry: &'static str, arguments: Vec<(&str, Value)>) -> Expression {
    let mut methods = expression.methods().to_vec();
    methods.push(call(entry, arguments));
    Expression::from_parts(expression.root().clone(), methods)
}

fn held(expression: Expression) -> Value {
    Value::Expression(expression)
}

fn list(items: Vec<Expression>) -> Value {
    Value::List(items.into_iter().map(held).collect())
}

fn columns(names: &[&str]) -> Value {
    Value::Columns(names.iter().map(|name| (*name).to_owned()).collect())
}

fn element() -> Expression {
    root("polars.element", Vec::new())
}

fn lit(value: Value) -> Expression {
    root("polars.lit", vec![("value", value)])
}

fn one() -> Expression {
    lit(Value::Integer(1))
}

fn null() -> Expression {
    lit(Value::Boolean(None))
}

fn col(name: &str) -> Expression {
    root("polars.col", vec![("name", columns(&[name]))])
}

fn len() -> Expression {
    root("polars.len", Vec::new())
}

fn method(expression: Expression, entry: &'static str) -> Expression {
    then(expression, entry, Vec::new())
}

fn with(expression: Expression, entry: &'static str, other: Expression) -> Expression {
    then(expression, entry, vec![("other", held(other))])
}

fn sum() -> Expression {
    method(element(), "Expr.sum")
}

fn count() -> Expression {
    method(element(), "Expr.len")
}

fn nulls() -> Expression {
    method(element(), "Expr.null_count")
}

fn between(expression: Expression, low: Expression, high: Expression) -> Expression {
    then(
        expression,
        "Expr.is_between",
        vec![("lower_bound", held(low)), ("upper_bound", held(high))],
    )
}

fn function(entry: &'static str, exprs: Vec<Expression>) -> Expression {
    root(entry, vec![("exprs", list(exprs))])
}

fn when_then_otherwise(
    predicate: Expression,
    value: Expression,
    otherwise: Expression,
) -> Expression {
    let condition = root("polars.when", vec![("predicates", list(vec![predicate]))]);
    let condition = then(condition, "When.then", vec![("statement", held(value))]);
    then(
        condition,
        "Then.otherwise",
        vec![("statement", held(otherwise))],
    )
}

fn input() -> Expression {
    Expression::input("p")
}

/// The body of `list.eval` or `list.agg` that `entry` is given after `receiver`.
fn evaluated(receiver: Expression, entry: &'static str, body: Expression) -> Expression {
    then(receiver, entry, vec![("expr", held(body))])
}

fn two_items() -> Expression {
    lit(Value::List(vec![Value::Integer(1), Value::Integer(2)]))
}

/// Each of `bodies` is judged as `constant` says.
fn judged(constant: bool, bodies: Vec<(&str, Expression)>) {
    let wrong: Vec<&str> = bodies
        .iter()
        .filter(|(_, body)| may_be_constant(body) != constant)
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(wrong, Vec::<&str>::new(), "constant: {constant}");
}

#[test]
fn a_scalar_body_that_reads_nothing_is_constant() {
    judged(
        true,
        vec![
            ("lit(1)", one()),
            ("lit(null)", null()),
            ("a connected value", input()),
            ("lit(1).sort()", method(one(), "Expr.sort")),
            ("lit(1).abs()", method(one(), "Expr.abs")),
            ("lit(1).implode()", method(one(), "Expr.implode")),
            ("lit(1) + lit(1)", with(one(), "Expr.add", one())),
            (
                "coalesce(lit(1), lit(1))",
                function("polars.coalesce", vec![one(), one()]),
            ),
            (
                "sum_horizontal(lit(1), lit(1))",
                function("polars.sum_horizontal", vec![one(), one()]),
            ),
            (
                "when(lit(True)).then(1).otherwise(1)",
                when_then_otherwise(lit(Value::Boolean(Some(true))), one(), one()),
            ),
            (
                "int_range(0, 3)",
                root(
                    "polars.int_range",
                    vec![("start", Value::Integer(0)), ("end", Value::Integer(3))],
                ),
            ),
        ],
    );
}

#[test]
fn a_body_that_reads_the_element_or_len_or_aggregates_is_not_constant() {
    judged(
        false,
        vec![
            ("element()", element()),
            ("first()", root("polars.first", Vec::new())),
            (
                "nth(0)",
                root(
                    "polars.nth",
                    vec![("indices", Value::List(vec![Value::Integer(0)]))],
                ),
            ),
            ("col(\"\")", col("")),
            (
                "element() * 0",
                with(element(), "Expr.mul", lit(Value::Integer(0))),
            ),
            ("len()", len()),
            ("element().sum()", sum()),
            ("lit(1).sum()", method(one(), "Expr.sum")),
            (
                "lit(1).sum().abs()",
                method(method(one(), "Expr.sum"), "Expr.abs"),
            ),
            ("lit(1) + len()", with(one(), "Expr.add", len())),
            (
                "element().lower_bound().sum()",
                method(method(element(), "Expr.lower_bound"), "Expr.sum"),
            ),
            (
                "element().implode().list.sum()",
                method(method(element(), "Expr.implode"), "Expr.list.sum"),
            ),
            (
                "coalesce(lit(1), element().sum())",
                function("polars.coalesce", vec![one(), sum()]),
            ),
            (
                "corr(lit(1), lit(1))",
                root("polars.corr", vec![("a", held(one())), ("b", held(one()))]),
            ),
            ("a hole", Expression::hole()),
        ],
    );
}

#[test]
fn a_body_that_reads_a_column_is_not_constant() {
    judged(
        false,
        vec![
            ("col(n)", col("n")),
            ("lit(1) + col(n)", with(one(), "Expr.add", col("n"))),
            ("col(n).lower_bound()", method(col("n"), "Expr.lower_bound")),
            (
                "first(\"n\")",
                root("polars.first", vec![("columns", columns(&["n"]))]),
            ),
            ("last()", root("polars.last", Vec::new())),
            (
                "nth(1)",
                root(
                    "polars.nth",
                    vec![("indices", Value::List(vec![Value::Integer(1)]))],
                ),
            ),
            (
                "when(n=1).then(1)",
                then(
                    root(
                        "polars.when",
                        vec![(
                            "constraints",
                            Value::Pairs(vec![(columns(&["n"]), held(one()))]),
                        )],
                    ),
                    "When.then",
                    vec![("statement", held(one()))],
                ),
            ),
            (
                "lit([1, 2]).list.eval(element() + col(n))",
                evaluated(
                    two_items(),
                    "Expr.list.eval",
                    with(element(), "Expr.add", col("n")),
                ),
            ),
        ],
    );
}

#[test]
fn a_bound_drops_what_it_follows() {
    judged(
        true,
        vec![
            (
                "element().lower_bound()",
                method(element(), "Expr.lower_bound"),
            ),
            (
                "element().sum().upper_bound()",
                method(sum(), "Expr.upper_bound"),
            ),
            ("len().lower_bound()", method(len(), "Expr.lower_bound")),
            (
                "element().lower_bound() + lit(1)",
                with(method(element(), "Expr.lower_bound"), "Expr.add", one()),
            ),
        ],
    );
}

#[test]
fn a_comparison_of_a_scalar_with_a_null_literal_is_constant() {
    let typed = root(
        "polars.lit",
        vec![("value", Value::Boolean(None)), ("dtype", Value::None)],
    );
    judged(
        true,
        vec![
            ("sum() == null", with(sum(), "Expr.eq", null())),
            ("null == sum()", with(null(), "Expr.eq", sum())),
            ("sum() != null", with(sum(), "Expr.ne", null())),
            ("sum() > null", with(sum(), "Expr.gt", null())),
            ("sum() >= null", with(sum(), "Expr.ge", null())),
            ("sum() < null", with(sum(), "Expr.lt", null())),
            ("sum() <= null", with(sum(), "Expr.le", null())),
            ("sum() > a typed null", with(sum(), "Expr.gt", typed)),
            ("len() == null", with(len(), "Expr.eq", null())),
            (
                "sum().is_between(0, null)",
                between(sum(), lit(Value::Integer(0)), null()),
            ),
            ("sum().is_between(null, 1)", between(sum(), null(), one())),
            (
                "sum() > a null.and_()",
                with(sum(), "Expr.gt", method(null(), "Expr.and_")),
            ),
            // The judge cannot tell what these give, so it takes them for a null.
            ("sum() > a connected value", with(sum(), "Expr.gt", input())),
            (
                "sum() > lit(1) + lit(1)",
                with(sum(), "Expr.gt", with(one(), "Expr.add", one())),
            ),
            (
                "sum() > lit(1).cast(Int8)",
                with(sum(), "Expr.gt", method(one(), "Expr.cast")),
            ),
        ],
    );
}

#[test]
fn a_comparison_of_missing_values_is_constant_where_some_dtype_does_not_hold_the_literal() {
    let first = || method(element(), "Expr.first");
    judged(
        true,
        vec![
            (
                "first().eq_missing(200)",
                with(first(), "Expr.eq_missing", lit(Value::Integer(200))),
            ),
            (
                "200 != sum(), of missing values",
                with(lit(Value::Integer(200)), "Expr.ne_missing", sum()),
            ),
            (
                "sum().eq_missing(-1)",
                with(sum(), "Expr.eq_missing", lit(Value::Integer(-1))),
            ),
            (
                "sum().ne_missing(1.5)",
                with(sum(), "Expr.ne_missing", lit(Value::Float(1.5))),
            ),
            (
                "sum().eq_missing(a connected value)",
                with(sum(), "Expr.eq_missing", input()),
            ),
        ],
    );
    judged(
        false,
        vec![
            (
                "sum().eq_missing(127)",
                with(sum(), "Expr.eq_missing", lit(Value::Integer(127))),
            ),
            (
                "sum().eq_missing(5.0)",
                with(sum(), "Expr.eq_missing", lit(Value::Float(5.0))),
            ),
            (
                "sum().eq_missing(\"a\")",
                with(sum(), "Expr.eq_missing", lit(Value::String("a".to_owned()))),
            ),
            (
                "sum().eq_missing(True)",
                with(sum(), "Expr.eq_missing", lit(Value::Boolean(Some(true)))),
            ),
            // Polars takes a null as a value here and reads the sum for it.
            (
                "sum().eq_missing(null)",
                with(sum(), "Expr.eq_missing", null()),
            ),
            (
                "element().eq_missing(200)",
                with(element(), "Expr.eq_missing", lit(Value::Integer(200))),
            ),
        ],
    );
}

#[test]
fn a_comparison_that_no_count_can_fail_is_constant() {
    let zero = || lit(Value::Integer(0));
    let less = || lit(Value::Integer(-1));
    judged(
        true,
        vec![
            ("len() >= 0", with(count(), "Expr.ge", zero())),
            ("0 <= len()", with(zero(), "Expr.le", count())),
            ("len() < 0", with(count(), "Expr.lt", zero())),
            ("0 > len()", with(zero(), "Expr.gt", count())),
            ("len() > -1", with(count(), "Expr.gt", less())),
            ("len() == -1", with(count(), "Expr.eq", less())),
            ("len() != -1", with(count(), "Expr.ne", less())),
            ("len() <= -1", with(count(), "Expr.le", less())),
            ("null_count() >= 0", with(nulls(), "Expr.ge", zero())),
            (
                "len().alias(a) >= 0",
                with(method(count(), "Expr.alias"), "Expr.ge", zero()),
            ),
            (
                "len().and_() >= 0",
                with(method(count(), "Expr.and_"), "Expr.ge", zero()),
            ),
            (
                "len().cast(Int8) >= 0",
                with(method(count(), "Expr.cast"), "Expr.ge", zero()),
            ),
        ],
    );
    judged(
        false,
        vec![
            ("len() > 0", with(count(), "Expr.gt", zero())),
            ("len() == 0", with(count(), "Expr.eq", zero())),
            ("len() <= 0", with(count(), "Expr.le", zero())),
            ("len() >= 1", with(count(), "Expr.ge", one())),
            (
                "count() >= 0",
                with(method(element(), "Expr.count"), "Expr.ge", zero()),
            ),
            // The function `len` is no method, whose count Polars does not fold.
            ("pl.len() >= 0", with(len(), "Expr.ge", zero())),
            ("len() >= null_count()", with(count(), "Expr.ge", nulls())),
        ],
    );
}

#[test]
fn a_comparison_of_each_element_or_of_two_values_that_vary_is_not_constant() {
    let field = then(
        element(),
        "Expr.struct.field",
        vec![("name", Value::Field("a".to_owned()))],
    );
    judged(
        false,
        vec![
            ("element() > null", with(element(), "Expr.gt", null())),
            ("null < element()", with(null(), "Expr.lt", element())),
            (
                "element().alias(a) > a connected value",
                with(method(element(), "Expr.alias"), "Expr.gt", input()),
            ),
            (
                "element().cast(Int8) == null",
                with(method(element(), "Expr.cast"), "Expr.eq", null()),
            ),
            (
                "(element() + 1) > null",
                with(with(element(), "Expr.add", one()), "Expr.gt", null()),
            ),
            ("field a > null", with(field, "Expr.gt", null())),
            (
                "element().is_between(0, null)",
                between(element(), lit(Value::Integer(0)), null()),
            ),
            ("sum() > 5", with(sum(), "Expr.gt", lit(Value::Integer(5)))),
            (
                "sum() > -5",
                with(sum(), "Expr.gt", lit(Value::Integer(-5))),
            ),
            (
                "first() == \"a\"",
                with(
                    method(element(), "Expr.first"),
                    "Expr.eq",
                    lit(Value::String("a".to_owned())),
                ),
            ),
            (
                "sum() == mean()",
                with(sum(), "Expr.eq", method(element(), "Expr.mean")),
            ),
            (
                "sum().is_between(0, 1)",
                between(sum(), lit(Value::Integer(0)), one()),
            ),
            (
                "when(sum() == null).then(1).otherwise(max())",
                when_then_otherwise(
                    with(sum(), "Expr.eq", null()),
                    one(),
                    method(element(), "Expr.max"),
                ),
            ),
        ],
    );
    judged(
        true,
        vec![
            (
                "when(sum() == null).then(1).otherwise(2)",
                when_then_otherwise(with(sum(), "Expr.eq", null()), one(), one()),
            ),
            (
                "element().sum() > null, after head",
                with(
                    method(method(element(), "Expr.head"), "Expr.sum"),
                    "Expr.gt",
                    null(),
                ),
            ),
            // A method that the judge does not take to keep each element.
            (
                "element().abs() > null",
                with(method(element(), "Expr.abs"), "Expr.gt", null()),
            ),
        ],
    );
}

#[test]
fn a_selection_that_can_leave_no_column_takes_what_it_stands_in() {
    let excluded = || root("polars.exclude", vec![("columns", columns(&["^.*$"]))]);
    let beside = |dropped: Expression| {
        function(
            "polars.coalesce",
            vec![one(), with(sum(), "Expr.add", dropped)],
        )
    };
    let field = |names: &[&str]| {
        let mut arguments = vec![("name", Value::Field(names[0].to_owned()))];
        if names.len() > 1 {
            arguments.push((
                "more_names",
                Value::List(vec![Value::Field(names[1].to_owned())]),
            ));
        }
        method(then(element(), "Expr.struct.field", arguments), "Expr.sum")
    };
    judged(
        true,
        vec![
            ("sum() + exclude(..)", beside(excluded())),
            ("sum() + all()", beside(root("polars.all", Vec::new()))),
            ("sum() + col(\"^x$\")", beside(col("^x$"))),
            ("sum() + col(\"*\")", beside(col("*"))),
            (
                "sum() + first(\"^x$\")",
                beside(root("polars.first", vec![("columns", columns(&["^x$"]))])),
            ),
            (
                "sum() + first().exclude(n)",
                beside(then(
                    root("polars.first", Vec::new()),
                    "Expr.exclude",
                    vec![("columns", columns(&["n"]))],
                )),
            ),
            (
                "sum() + nth(1, strict=False)",
                beside(root(
                    "polars.nth",
                    vec![
                        ("indices", Value::List(vec![Value::Integer(1)])),
                        ("strict", Value::Boolean(Some(false))),
                    ],
                )),
            ),
            ("sum() + nth()", beside(root("polars.nth", Vec::new()))),
            ("field(\"^x$\").sum()", field(&["^x$"])),
            ("field(a, b).sum()", field(&["a", "b"])),
            (
                "element().struct.unnest()",
                method(element(), "Expr.struct.unnest"),
            ),
            // In a body in the body.
            (
                "element().list.eval(element() + exclude(..))",
                evaluated(
                    element(),
                    "Expr.list.eval",
                    with(element(), "Expr.add", excluded()),
                ),
            ),
        ],
    );
    judged(
        false,
        vec![
            ("field(a).sum()", field(&["a"])),
            ("sum() + col(n)", beside(col("n"))),
        ],
    );
}

/// `entry` of `names`, as a document writes `first` and the parameters of `col` after its first:
/// the names in a list.
fn names_in_a_list(names: &[&str]) -> Value {
    Value::List(names.iter().map(|name| columns(&[name])).collect())
}

#[test]
fn first_of_names_in_a_list_is_no_element() {
    let first = |names: &[&str]| root("polars.first", vec![("columns", names_in_a_list(names))]);
    let summed_beside = |other: Expression| with(sum(), "Expr.add", other);
    let col_and = |names: &[&str]| {
        root(
            "polars.col",
            vec![
                ("name", columns(&["n"])),
                ("more_names", names_in_a_list(names)),
            ],
        )
    };
    judged(
        true,
        vec![
            // A pattern can leave no column, which takes what stands beside it with it.
            ("sum() + first(\"^x$\")", summed_beside(first(&["^x$"]))),
            (
                "coalesce(lit(1), sum() + first(\"^x$\"))",
                function(
                    "polars.coalesce",
                    vec![one(), summed_beside(first(&["^x$"]))],
                ),
            ),
            (
                "sum() + col(\"n\", \"^x$\")",
                summed_beside(col_and(&["^x$"])),
            ),
        ],
    );
    judged(
        false,
        vec![
            // It reads the column that it names, and not the elements.
            (
                "first(\"n\").lower_bound()",
                method(first(&["n"]), "Expr.lower_bound"),
            ),
            ("sum() + first(\"n\")", summed_beside(first(&["n"]))),
        ],
    );
}

#[test]
fn a_body_in_the_body_leaves_the_value_it_follows_as_it_is() {
    judged(
        true,
        vec![
            (
                "lit([1, 2]).list.eval(element())",
                evaluated(two_items(), "Expr.list.eval", element()),
            ),
            (
                "lit(1).implode().list.eval(element())",
                evaluated(method(one(), "Expr.implode"), "Expr.list.eval", element()),
            ),
        ],
    );
    judged(
        false,
        vec![
            (
                "element().list.eval(lit(1))",
                evaluated(element(), "Expr.list.eval", one()),
            ),
            (
                "element().implode().list.eval(element())",
                evaluated(
                    method(element(), "Expr.implode"),
                    "Expr.list.eval",
                    element(),
                ),
            ),
        ],
    );
}

/// A literal of `value` with an explicit `dtype`.
fn typed(value: Value, dtype: Dtype) -> Expression {
    root(
        "polars.lit",
        vec![
            ("value", value),
            (
                "dtype",
                Value::Dtype(DocumentDtype::new(dtype, TimeZonePolicy::Validate).expect("a dtype")),
            ),
        ],
    )
}

#[test]
fn a_literal_is_held_by_its_value_and_its_explicit_dtype() {
    let missing = |literal: Expression| with(sum(), "Expr.eq_missing", literal);
    judged(
        true,
        vec![
            (
                "a string of an explicit dtype that is no string",
                missing(typed(Value::String("a".to_owned()), Dtype::Int64)),
            ),
            (
                "a Boolean of an explicit dtype that is no Boolean",
                missing(typed(Value::Boolean(Some(true)), Dtype::Int8)),
            ),
            (
                "1 of an explicit dtype that is not numeric",
                missing(typed(Value::Integer(1), Dtype::String)),
            ),
            (
                "sum() > a literal of the dtype Null",
                with(sum(), "Expr.gt", typed(Value::Integer(1), Dtype::Null)),
            ),
            (
                "len() >= -0.5",
                with(count(), "Expr.ge", lit(Value::Float(-0.5))),
            ),
            // The judge cannot tell what a count gives against a string.
            (
                "len() >= \"a\"",
                with(count(), "Expr.ge", lit(Value::String("a".to_owned()))),
            ),
        ],
    );
    judged(
        false,
        vec![
            (
                "sum().eq_missing(5 of Int8)",
                missing(typed(Value::Integer(5), Dtype::Int8)),
            ),
            (
                "len() > 0.5",
                with(count(), "Expr.gt", lit(Value::Float(0.5))),
            ),
        ],
    );
}

#[test]
fn a_call_that_is_taken_out_leaves_the_value_it_follows() {
    // `eq_missing` reads the sum for a literal that each dtype holds, and keeps it where the
    // literal stays one.
    let five = || lit(Value::Integer(5));
    let none = |entry| then(five(), entry, vec![("others", Value::List(Vec::new()))]);
    let one_of = |n| then(five(), "Expr.gather_every", vec![("n", Value::Integer(n))]);
    let compared = |other| with(sum(), "Expr.eq_missing", other);
    judged(
        false,
        vec![
            ("sum().eq_missing(5.and_([]))", compared(none("Expr.and_"))),
            ("sum().eq_missing(5.or_([]))", compared(none("Expr.or_"))),
            ("sum().eq_missing(5.gather_every(1))", compared(one_of(1))),
        ],
    );
    // The judge cannot tell what these give, so it takes them for a null.
    judged(
        true,
        vec![("sum().eq_missing(5.gather_every(2))", compared(one_of(2)))],
    );
}

#[test]
fn a_value_written_alone_is_a_literal() {
    let compared = |other| then(sum(), "Expr.gt", vec![("other", other)]);
    judged(true, vec![("sum() > None", compared(Value::None))]);
    judged(false, vec![("sum() > 5", compared(Value::Integer(5)))]);
}

#[test]
fn a_selection_in_a_constraint_takes_what_it_stands_in() {
    let excluded = root("polars.exclude", vec![("columns", columns(&["^.*$"]))]);
    let condition = root(
        "polars.when",
        vec![(
            "constraints",
            Value::Pairs(vec![(columns(&["n"]), held(excluded))]),
        )],
    );
    let condition = then(condition, "When.then", vec![("statement", held(sum()))]);
    judged(true, vec![("when(n=exclude(..)).then(sum())", condition)]);
}

#[test]
fn a_scalar_that_holds_a_source_of_a_count_may_be_a_count_whatever_follows_the_source() {
    let zero = || lit(Value::Integer(0));
    let is_null = || method(element(), "Expr.is_null");
    let at_least_zero = |count| with(count, "Expr.ge", zero());
    let not_twice = method(method(count(), "Expr.not_"), "Expr.not_");
    let sorted_by_nothing = then(
        count(),
        "Expr.sort_by",
        vec![("by", Value::List(Vec::new()))],
    );
    let missing = then(element(), "Expr.eq_missing", vec![("other", held(null()))]);
    let big = || lit(Value::Integer(5_000_000_000));
    judged(
        true,
        vec![
            (
                "element().is_null().sum() >= 0",
                at_least_zero(method(is_null(), "Expr.sum")),
            ),
            (
                "element().is_not_null().sum() >= 0",
                at_least_zero(method(method(element(), "Expr.is_not_null"), "Expr.sum")),
            ),
            (
                "lit(1).is_null().sum() >= 0",
                at_least_zero(method(method(one(), "Expr.is_null"), "Expr.sum")),
            ),
            (
                "element().is_null().alias(a).sum() >= 0",
                at_least_zero(method(method(is_null(), "Expr.alias"), "Expr.sum")),
            ),
            (
                "element().eq_missing(null).sum() >= 0",
                at_least_zero(method(missing, "Expr.sum")),
            ),
            (
                "element().sort().len() >= 0",
                at_least_zero(method(method(element(), "Expr.sort"), "Expr.len")),
            ),
            (
                "element().drop_nulls().len() >= 0",
                at_least_zero(method(method(element(), "Expr.drop_nulls"), "Expr.len")),
            ),
            ("len().not_().not_() >= 0", at_least_zero(not_twice)),
            ("len().sort_by([]) >= 0", at_least_zero(sorted_by_nothing)),
            (
                "len().abs() >= 0",
                at_least_zero(method(count(), "Expr.abs")),
            ),
            (
                "(sum() / len()) >= 0",
                at_least_zero(with(sum(), "Expr.truediv", count())),
            ),
            (
                "coalesce(len(), 1) >= 0",
                at_least_zero(function("polars.coalesce", vec![count(), one()])),
            ),
            (
                "len() >= False",
                with(count(), "Expr.ge", lit(Value::Boolean(Some(false)))),
            ),
            (
                "len() < False",
                with(count(), "Expr.lt", lit(Value::Boolean(Some(false)))),
            ),
            (
                "len().is_between(0, 5_000_000_000)",
                between(count(), zero(), big()),
            ),
            (
                "null_count().is_between(0, 5_000_000_000)",
                between(nulls(), zero(), big()),
            ),
            (
                "len().is_between(-1, 5)",
                between(count(), lit(Value::Integer(-1)), lit(Value::Integer(5))),
            ),
            (
                "lit(0).is_between(len(), 1000)",
                between(zero(), count(), lit(Value::Integer(1000))),
            ),
            (
                "lit(0).is_between(-1000, len())",
                between(zero(), lit(Value::Integer(-1000)), count()),
            ),
            (
                "element().max().is_between(len(), 5_000_000_000)",
                between(method(element(), "Expr.max"), count(), big()),
            ),
        ],
    );
    judged(
        false,
        vec![
            // A count of one value for each element is compared with each.
            ("element().is_null() >= 0", at_least_zero(is_null())),
            (
                "element().is_null() == False",
                with(is_null(), "Expr.eq", lit(Value::Boolean(Some(false)))),
            ),
            (
                "element().is_null().any() == True",
                with(
                    method(is_null(), "Expr.any"),
                    "Expr.eq",
                    lit(Value::Boolean(Some(true))),
                ),
            ),
            ("len() > 0", with(count(), "Expr.gt", zero())),
            ("len() >= sum()", with(count(), "Expr.ge", sum())),
            (
                "len().is_between(0, 2**32 - 1)",
                between(count(), zero(), lit(Value::Integer(4_294_967_295))),
            ),
            (
                "len().is_between(0, len())",
                between(count(), zero(), count()),
            ),
            (
                "element().max().is_between(0, len())",
                between(method(element(), "Expr.max"), zero(), count()),
            ),
        ],
    );
}

#[test]
fn a_literal_that_polars_may_hold_as_another_value_is_unknown() {
    let at_least = |literal: Expression| with(count(), "Expr.ge", literal);
    let latest = || method(element(), "Expr.max");
    let since = |literal: Expression| with(latest(), "Expr.ge", literal);
    let date = |days| typed(Value::Integer(days), Dtype::Date);
    let moment = |value, unit| typed(Value::Integer(value), Dtype::Datetime(unit, None));
    let above_int128 = Value::String("170141183460469231731687303715884105728".to_owned());
    judged(
        true,
        vec![
            // A float is truncated by an integer dtype.
            (
                "len() >= 0.5 of Int64",
                at_least(typed(Value::Float(0.5), Dtype::Int64)),
            ),
            (
                "len() < 0.5 of UInt32",
                with(count(), "Expr.lt", typed(Value::Float(0.5), Dtype::UInt32)),
            ),
            // A temporal value past the range of nanoseconds is null.
            ("max() >= a date of 9999", since(date(2_932_896))),
            ("max() >= a date of 1600", since(date(-135_140))),
            (
                "max() >= a moment in us past nanoseconds",
                since(moment(400_000_000_000_000_000, TimeUnit::Microseconds)),
            ),
            (
                "max() >= a length in ms past nanoseconds",
                since(typed(
                    Value::Integer(400_000_000_000_000),
                    Dtype::Duration(TimeUnit::Milliseconds),
                )),
            ),
            // An integer that its dtype does not hold.
            (
                "max() == a UInt128 above the range of Int128",
                with(latest(), "Expr.eq", typed(above_int128, Dtype::UInt128)),
            ),
            (
                "max() >= 200 of Int8",
                since(typed(Value::Integer(200), Dtype::Int8)),
            ),
            (
                "max() >= -1 of UInt8",
                since(typed(Value::Integer(-1), Dtype::UInt8)),
            ),
            (
                "max() >= 1e300 of Float32",
                since(typed(Value::Float(1e300), Dtype::Float32)),
            ),
            (
                "max() >= a time past midnight",
                since(typed(Value::Integer(100_000_000_000_000), Dtype::Time)),
            ),
        ],
    );
    judged(
        false,
        vec![
            ("max() >= a date", since(date(20_000))),
            (
                "max() >= the last date of nanoseconds",
                since(date(106_751)),
            ),
            (
                "max() >= a moment in ns",
                since(moment(i64::MAX, TimeUnit::Nanoseconds)),
            ),
            (
                "max() >= 200 of UInt8",
                since(typed(Value::Integer(200), Dtype::UInt8)),
            ),
            (
                "len() >= 1 of Int64",
                at_least(typed(Value::Integer(1), Dtype::Int64)),
            ),
        ],
    );
}

#[test]
fn an_is_between_after_a_value_that_does_not_vary_may_drop_what_a_bound_reads() {
    let small = |value| typed(Value::Integer(value), Dtype::Int8);
    let largest = || method(element(), "Expr.max");
    let big = || lit(Value::Integer(-200));
    judged(
        true,
        vec![
            (
                "lit(0 of Int8).is_between(max(), -200)",
                between(small(0), largest(), big()),
            ),
            (
                "lit(0 of Int8).is_between(200, max())",
                between(small(0), lit(Value::Integer(200)), largest()),
            ),
            (
                "lit(0 of Int8).is_between(element(), -200)",
                between(small(0), element(), big()),
            ),
            // The judge takes each after such a value for one that may drop.
            (
                "lit(0).is_between(sum(), 10)",
                between(lit(Value::Integer(0)), sum(), lit(Value::Integer(10))),
            ),
        ],
    );
    judged(
        false,
        vec![
            (
                "max().is_between(sum(), -200)",
                between(largest(), sum(), big()),
            ),
            (
                "element().is_between(0, 10)",
                between(element(), lit(Value::Integer(0)), lit(Value::Integer(10))),
            ),
        ],
    );
}

#[test]
fn a_key_that_orders_a_value_is_no_part_of_it() {
    let keys = |expression, entry, parameter: &str, key| {
        then(expression, entry, vec![(parameter, list(vec![key]))])
    };
    let sorted = |value, key| keys(value, "Expr.sort_by", "by", key);
    let ranked = |entry, key| keys(one(), entry, "by", key);
    let ordered = |key| keys(one(), "Expr.over", "order_by", key);
    judged(
        true,
        vec![
            ("lit(1).sort_by(element().sum())", sorted(one(), sum())),
            ("lit(1).sort_by(len())", sorted(one(), len())),
            ("lit(1).sort_by(lit(1))", sorted(one(), one())),
            ("lit(1).sort_by(element())", sorted(one(), element())),
            (
                "lit(1).sort_by(lit(1), more_by=element())",
                then(
                    one(),
                    "Expr.sort_by",
                    vec![
                        ("by", list(vec![one()])),
                        ("more_by", list(vec![element()])),
                    ],
                ),
            ),
            (
                "lit(1).top_k_by(element())",
                ranked("Expr.top_k_by", element()),
            ),
            (
                "lit(1).bottom_k_by(element().sum())",
                ranked("Expr.bottom_k_by", sum()),
            ),
            ("lit(1).over(order_by=element())", ordered(element())),
        ],
    );
    judged(
        false,
        vec![
            ("element().sort_by(lit(1))", sorted(element(), one())),
            (
                "element().sum().sort_by(element())",
                sorted(sum(), element()),
            ),
            // Polars takes the key out, and the column stays a column of the body, which keeps
            // Polars from evaluating it by element.
            ("lit(1).sort_by(col(n))", sorted(one(), col("n"))),
            // An aggregation varies whatever its key.
            (
                "lit(1).max_by(lit(1))",
                then(one(), "Expr.max_by", vec![("by", held(one()))]),
            ),
            (
                "lit(1).min_by(element())",
                then(one(), "Expr.min_by", vec![("by", held(element()))]),
            ),
            // A partition is no key of an order.
            (
                "lit(1).over(element())",
                keys(one(), "Expr.over", "partition_by", element()),
            ),
            // The value of `arg_sort_by` is the positions of its keys.
            (
                "arg_sort_by(element())",
                function("polars.arg_sort_by", vec![element()]),
            ),
        ],
    );
}

#[test]
fn an_item_of_a_struct_body_makes_no_body_vary() {
    let in_a_struct = |receiver: Expression, item: Expression| {
        then(
            receiver,
            "Expr.struct.eval",
            vec![("exprs", list(vec![item]))],
        )
    };
    let field = || {
        root(
            "polars.field",
            vec![("name", Value::List(vec![Value::Field("x".to_owned())]))],
        )
    };
    // Polars computes what a struct body gives from the struct it follows, and drops an item that
    // no later call reads.
    for item in [method(field(), "Expr.sum"), col("k"), element()] {
        assert!(may_be_constant(&in_a_struct(one(), item)));
    }
    assert!(!may_be_constant(&in_a_struct(element(), one())));
}
