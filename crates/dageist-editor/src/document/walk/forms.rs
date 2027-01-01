//! The forms Polars refuses or panics on whatever the tables say of them, which the walk
//! refuses by a rule of its own before it asks the tables.

use dageist_catalog::allowed::{
    Context, Outer, Representative, ResultLength, ShiftFill, dtype_a_cast_reads,
    forbids_argument_of_classes, forbids_constants, forbids_shift_fill, holds_a_null_literal,
    rule_forbids_a_cast, rule_forbids_a_literal_beside_values_in_a_group,
    rule_forbids_a_name_kept_of_no_column, rule_forbids_a_range_that_cannot_be_made,
    rule_forbids_a_receiver, rule_forbids_a_receiver_as_called, rule_refusal, rule_refusal_because,
};
use dageist_catalog::binning::{category_slice_length_refused, category_target_refused};
use dageist_catalog::call::{
    constants, hist_bin_count_refused, hist_given_refused, hist_list_null_refused,
    hist_list_type_refused, week_mask_refused,
};
use dageist_engine_contract::{Call, Dtype, EngineError, Refusal, Rule, Value};

use super::counts::{
    extension_count_unreadable, given_values_beside_a_literal, negative_or_float_slice_length,
    repeat_count_unreadable,
};
use super::integers::reads_another_integer;
use super::{Around, Cur, Operand, Taken, Walker};
use crate::document::model::admitted_entry;

impl Walker<'_> {
    /// The refusal of a call that Polars refuses or panics on whatever the tables say of it, which
    /// is said before they are asked, or `None` where the call is none of those.
    pub(super) fn refused_before_the_tables(
        &mut self,
        method: &Call,
        arguments: &[(String, Operand)],
        context: Context,
        cur: &Cur,
        around: Around<'_>,
    ) -> Result<Option<Refusal>, EngineError> {
        let Around {
            follows_dynamic_in_supertype,
            follows_a_dynamic_value,
            widened,
            literal: receiver_is_literal,
            categories: receiver_categories,
            string: receiver_string,
            carried,
            exact,
            width,
            alone,
            followed_by_an_aggregation,
            reads_no_column,
            body,
            follows_a_null_literal,
            ..
        } = around;
        let entry = admitted_entry(method);
        // What the categories of the values and the string literals decide, which the tables,
        // measured on one set of categories with columns, do not say.
        let receiver_class = match cur {
            Cur::Value { dtype, .. } => *dtype,
            _ => None,
        };
        let receiver_held = self.held_categories(receiver_categories, around.fields, carried);
        if let Some((rule, said)) = self.categories_refused(
            method,
            arguments,
            receiver_held.as_ref(),
            receiver_string,
            receiver_class,
        ) {
            return Ok(Some(rule_refusal_because(rule, &said)));
        }
        if let Some(body) = body
            && let Some(rule) = self.body_refused(&body, cur, carried, context)
        {
            return Ok(Some(rule_refusal(rule)));
        }
        // A value of no class, such as a list of lists, is not asked of the tables.
        // `struct.json_encode` panics in Polars on one that holds `Binary`, which the dtype that
        // the walk carries says.
        if matches!(cur, Cur::Value { dtype: None, .. })
            && entry.id().as_str() == "Expr.struct.json_encode"
            && let Some(dtype) = carried
            && let Err(refusal) = rule_forbids_a_receiver(entry, dtype)
        {
            return Ok(Some(refusal));
        }
        // What an option makes of a value of no class is refused by the dtype that the walk
        // carries. Polars reads the constants of a slice as it builds it, before the dtype, so
        // the walk does not apply the dtype rule to a slice whose constants Polars refuses. A
        // run that reads the dtypes of the values applies it there, before it builds the
        // constants.
        if matches!(cur, Cur::Value { dtype: None, .. })
            && let Some(dtype) = carried
            && forbids_constants(
                entry.id().as_str(),
                &constants(method, entry),
                &[("as_array", "true")],
                width,
            )
            .is_none()
            && let Err(refusal) = rule_forbids_a_receiver_as_called(method, dtype)
        {
            return Ok(Some(refusal));
        }
        // A cast, followed or given to a call that casts what it is given, gives rows of another
        // dtype than it names for some dtypes of the values.
        let followed = value_of_a_cast(receiver_class, carried.or(exact))
            .map(|dtype| (None, dtype_a_cast_reads(dtype, follows_a_null_literal)));
        let given = arguments.iter().filter_map(|(name, operand)| {
            let full = operand
                .full
                .or(operand.carried)
                .or(operand.exact)
                .map(|at| &self.fulls[at.0]);
            let null_literal = matches!(
                method.argument(name),
                Some(Value::Expression(given))
                    if holds_a_null_literal(given, given.methods().len())
            );
            let dtype = value_of_a_cast(operand.dtype, full)?;
            Some((Some(name.as_str()), dtype_a_cast_reads(dtype, null_literal)))
        });
        for (parameter, dtype) in followed.into_iter().chain(given) {
            if let Err(refusal) = rule_forbids_a_cast(method, parameter, &dtype) {
                return Ok(Some(refusal));
            }
        }
        // `name.keep` keeps the name of the first column the expression reads, and Polars refuses
        // an expression that reads none, whatever the rows.
        if reads_no_column
            && entry.id().as_str() == "Expr.name.keep"
            && let Err(refusal) = rule_forbids_a_name_kept_of_no_column()
        {
            return Ok(Some(refusal));
        }
        // The holidays are a list of dates, whatever the call follows, which Polars finds when it
        // works out the schema: the tables say it of the dtypes the receiver and the holidays are,
        // and not of a receiver that is a numeric literal without an explicit dtype. A week
        // mask Python refuses is refused first, before it asks Polars.
        if week_mask_refused(method, entry).is_none()
            && let Some(said) = self.holidays_refused(entry, arguments)
        {
            return Ok(Some(rule_refusal_because(
                Rule::HolidaysAreAListOfDates,
                &said,
            )));
        }
        // A numeric literal without an explicit dtype is no list of indices, no array to multiply
        // by and no value of a supertype with an array, which Polars finds when it works out the
        // schema.
        if let Some(said) = self.flat_number_refused(entry, cur, follows_a_dynamic_value, arguments)
        {
            return Ok(Some(rule_refusal_because(Rule::FlatNumberIsNoList, &said)));
        }
        // A window is refused a value of one row that a part widened, whose output is longer than
        // its input.
        if widened && entry.id().as_str() == "Expr.over" && self.a_length_may_refuse() {
            return Ok(Some(rule_refusal(Rule::WindowInputIsNotWidened)));
        }
        // Polars cannot extract the length that slices a value from a negative numeric literal,
        // whatever the value and its dtype are, so it is said first.
        if let Some(said) = negative_or_float_slice_length(method, self.questions)?
            && let Err(refusal) = rule_forbids_a_range_that_cannot_be_made(&said)
        {
            return Ok(Some(refusal));
        }
        // The counts of `repeat_by` are cast to a `UInt32`, which Polars refuses a literal that
        // does not cast for, whatever the rows.
        if let Some(said) = repeat_count_unreadable(method, self.questions)?
            && let Err(refusal) = rule_forbids_a_range_that_cannot_be_made(&said)
        {
            return Ok(Some(refusal));
        }
        // Python takes the `length` of `cat.slice` as an unsigned integer, and Polars gives
        // `cat.to` a `Categorical` or an `Enum` alone.
        if let Some(said) = category_slice_length_refused(method)
            && let Err(refusal) = rule_forbids_a_range_that_cannot_be_made(&said)
        {
            return Ok(Some(refusal));
        }
        if let Some((rule, said)) = category_target_refused(method) {
            return Ok(Some(rule_refusal_because(rule, &said)));
        }
        // `hist` refuses what it is given in the order Python reads it: the list of edges as a
        // `Series`, the count of bins as an unsigned integer, then, in Polars, a null in the list,
        // the dtype of edges that are an expression and what stands beside the edges.
        if let Some((rule, said)) = hist_list_type_refused(method)
            .or_else(|| hist_bin_count_refused(method))
            .or_else(|| hist_list_null_refused(method))
            .or_else(|| {
                let (_, bins) = arguments.iter().find(|(name, _)| name == "bins")?;
                let class = bins.dtype.filter(|_| bins.known)?;
                forbids_argument_of_classes(
                    entry.id().as_str(),
                    "bins",
                    Representative::Null,
                    class,
                )
            })
            .or_else(|| hist_given_refused(method))
        {
            return Ok(Some(rule_refusal_because(rule, &said)));
        }
        // The number of values `extend_constant` adds is cast to an unsigned integer, which
        // Polars refuses a numeric literal that is no such integer for, and panics on where it
        // streams.
        if let Some(said) = extension_count_unreadable(method, self.questions)?
            && let Err(refusal) = rule_forbids_a_range_that_cannot_be_made(&said)
        {
            return Ok(Some(refusal));
        }
        // A window takes a value as long as its group. A value that a method took of a scalar is
        // that of no row of it, where the aggregate of a scalar is the value of the group, unless
        // the window joins the values of a group or explodes them.
        // A call that ranks the rows of the group by such a value is refused by it whatever the
        // window makes of the values, as the key of the ranking is a scalar where the
        // group has many, so its refusal names no `mapping_strategy`.
        let ranked = matches!(
            cur,
            Cur::Value {
                taken: Taken { ranked: true, .. },
                ..
            }
        );
        if entry.id().as_str() == "Expr.over"
            && (matches!(
                cur,
                Cur::Value {
                    result_length: ResultLength::Scalar,
                    taken: Taken { window: true, .. },
                    ..
                }
            ) && !matches!(
                method.argument("mapping_strategy"),
                Some(Value::Choice(word)) if word == "join" || word == "explode"
            ) || ranked)
            && self.a_length_may_refuse()
        {
            return Ok(Some(match method.argument("mapping_strategy") {
                Some(Value::Choice(word)) if !ranked => rule_refusal_because(
                    Rule::WindowInputIsNotCounted,
                    &format!("`mapping_strategy=\"{word}\"`"),
                ),
                _ => rule_refusal(Rule::WindowInputIsNotCounted),
            }));
        }
        // A group evaluates what maps a literal, and what replaces the values of one, with kernels
        // that take no values beside it, as the aggregate of a pivot does for the values of each
        // group it makes.
        if matches!(*cur, Cur::Value { .. })
            && receiver_is_literal
            && matches!(
                context.outer(),
                Outer::Aggregate | Outer::Having | Outer::PivotAggregate
            )
            && !self.has_no_key()
            && let Some((parameter, given)) = given_values_beside_a_literal(
                entry,
                arguments,
                context.outer(),
                alone,
                followed_by_an_aggregation,
            )
            && let Err(refusal) = rule_forbids_a_literal_beside_values_in_a_group(parameter, given)
        {
            return Ok(Some(refusal));
        }
        // A value that `is_in` looks up in a list gathered from numeric literals without an
        // explicit dtype, which is made of literals alone or reads an integer other than an
        // `Int32`: Polars makes the set to look in as a series of the dynamic dtype, and panics
        // where the value is made of literals, and where it is the other, which is the
        // dtype that dynamic literals fall back to, as a group by or a window evaluates it, in
        // the engine that runs it in memory.
        if ((matches!(*cur, Cur::Value { .. }) && receiver_is_literal)
            || reads_another_integer(cur))
            && method.entry_id() == "Expr.is_in"
            && arguments
                .iter()
                .any(|(name, operand)| name == "other" && operand.gathered_dynamic)
        {
            return Ok(Some(rule_refusal(Rule::LookupListIsTyped)));
        }
        // The least or the greatest value of a dynamic literal: the dynamic dtype has no
        // bound to say, and Polars refuses it at schema resolution.
        if follows_a_dynamic_value
            && matches!(method.entry_id(), "Expr.lower_bound" | "Expr.upper_bound")
        {
            return Ok(Some(rule_refusal(Rule::BoundNeedsADtype)));
        }
        // A dynamic literal, reinterpreted: Polars refuses it for a `dtype` at schema
        // resolution, and for `signed` at execution, as the dtype it resolves is the
        // one the literal falls back to and the rows are made of the dynamic one. The tables read
        // such a literal as the dtype it falls back to and would say it is allowed.
        if follows_a_dynamic_value && method.entry_id() == "Expr.reinterpret" {
            return Ok(Some(rule_refusal(Rule::OpenNumberIsNotReinterpreted)));
        }
        // A dynamic literal, floor divided, or with the quotient rounded toward zero, by a value
        // that Polars casts to no number beside it: a `Null`, a `Categorical`, an `Enum` or a
        // `Binary`, and a `Boolean` beside a float literal, which it casts beside an integer one.
        // Polars casts neither operand and panics where its kernel borrows the divisor as a series
        // of the dtype the dynamic literal falls back to.
        if let Cur::Value { dtype, .. } = *cur
            && follows_dynamic_in_supertype
            && matches!(method.entry_id(), "Expr.floordiv" | "Expr.truncdiv")
            && arguments.iter().any(|(name, operand)| {
                name == "other"
                    && operand.known
                    && operand
                        .dtype
                        .is_some_and(|divisor| is_no_floor_divisor(divisor, dtype))
            })
        {
            return Ok(Some(rule_refusal(
                Rule::OpenNumberFloorDivisorBecomesNumeric,
            )));
        }
        // A date, a `Datetime`, a `Duration` or a `Time` shifted with a fill that is a numeric
        // literal without an explicit dtype: Polars resolves the shift as the dtype of what it
        // shifts and builds the fill as another, and panics in some contexts, in its streaming
        // engine, where it reads the values it built. The walk requires the fill to have a dtype
        // wherever the shift stands, so that it need not follow the values to the context that
        // reads them.
        if matches!(
            cur,
            Cur::Value {
                dtype: Some(
                    Representative::Date
                        | Representative::Time
                        | Representative::Datetime
                        | Representative::DatetimeZoned
                        | Representative::Duration
                ),
                ..
            }
        ) && method.entry_id() == "Expr.shift"
            && arguments
                .iter()
                .any(|(name, operand)| name == "fill_value" && operand.dynamic_in_supertype)
        {
            // The clause is the literal as written, where it is one; the shifted dtype is the
            // case's.
            return Ok(Some(
                match method
                    .argument("fill_value")
                    .and_then(numeric_literal_written)
                {
                    Some(written) => rule_refusal_because(
                        Rule::MomentIsNotShiftedInAnOpenNumber,
                        &format!("`fill_value={written}`"),
                    ),
                    None => rule_refusal(Rule::MomentIsNotShiftedInAnOpenNumber),
                },
            ));
        }
        // A shift filled with a value that has no dtype in common with what it shifts: a list, an
        // array, a struct, a binary, a categorical or an enum filled with a numeric literal
        // without an explicit dtype, a binary, a categorical or an enum filled with a value
        // of another dtype than a string, the dtype Null and its own, or a value of one of
        // those dtypes filling another. Two values of one of these classes of other categories are
        // refused above. Polars' development branch refuses such a pair at
        // the schema resolution of the shift, all but a struct filled with a numeric
        // literal without an explicit dtype, an upcast it marks to raise an error in 3.0;
        // Polars 2.2.0 does not refuse them at schema resolution, and refuses some, panics
        // on some and gives a column for others at execution.
        if method.entry_id() == "Expr.shift"
            && let Some((_, fill)) = arguments.iter().find(|(name, _)| name == "fill_value")
            && let Some(shifted) = receiver_class
            // The dtype of the fill, where the walk follows every part of it.
            && let held = self.dtype_given(fill)
            && let Some(filled) = if fill.dynamic_in_supertype {
                Some(ShiftFill::LiteralWithoutDtype)
            } else if fill.known {
                fill.dtype.map(|class| match &held {
                    Some(dtype) => ShiftFill::Dtype(dtype),
                    None => ShiftFill::Class(class),
                })
            } else {
                None
            }
            && let Some((rule, said)) = forbids_shift_fill(shifted, filled)
        {
            return Ok(Some(rule_refusal_because(rule, &said)));
        }
        // A literal clipped by a struct: Polars reads the struct as the bound of the literal it
        // clips through a kernel that borrows the literal's series from it, and panics,
        // where it refuses the clip of a string, a Boolean or a null as no dtype it takes.
        if matches!(*cur, Cur::Value { .. })
            && receiver_is_literal
            && method.entry_id() == "Expr.clip"
            && let Some((name, _)) = arguments.iter().find(|(name, operand)| {
                matches!(name.as_str(), "lower_bound" | "upper_bound")
                    && operand.known
                    && operand.dtype == Some(Representative::Struct)
            })
        {
            return Ok(Some(rule_refusal_because(
                Rule::StructIsNoBoundOfALiteral,
                &format!("`{name}`"),
            )));
        }
        // A struct filled with a numeric literal without an explicit dtype, as a key of a group by:
        // Polars fills it with a struct of the literal, and its streaming engine panics where the
        // filled struct is a key of the groups, or refuses the cast of the literal to a string
        // field of the struct.
        if matches!(
            cur,
            Cur::Value {
                dtype: Some(Representative::Struct),
                ..
            }
        ) && context.outer() == Outer::GroupKey
            && context.nested().is_none()
            && method.entry_id() == "Expr.fill_null"
            && arguments
                .iter()
                .any(|(name, operand)| name == "value" && operand.dynamic_in_supertype)
        {
            return Ok(Some(rule_refusal(Rule::StructKeyIsNotFilledWithANumber)));
        }
        Ok(None)
    }
}

/// Whether Polars casts `divisor` to no number beside a dynamic literal of the class `literal`,
/// where the walk knows it: a `Boolean` is cast beside an integer literal, not beside a float one.
fn is_no_floor_divisor(divisor: Representative, literal: Option<Representative>) -> bool {
    match divisor {
        Representative::Null
        | Representative::Categorical
        | Representative::Enum
        | Representative::Binary => true,
        Representative::Boolean => matches!(
            literal,
            Some(Representative::Float16 | Representative::Float32 | Representative::Float64)
        ),
        _ => false,
    }
}

/// An integer or float literal as the text form writes it, where `value` is one, given alone or
/// as `pl.lit` of one with no methods.
fn numeric_literal_written(value: &Value) -> Option<String> {
    let value = match value {
        Value::Expression(expression) => match expression.root() {
            dageist_engine_contract::Root::Call(root)
                if root.entry_id() == "polars.lit" && expression.methods().is_empty() =>
            {
                root.argument("value")?
            }
            _ => return None,
        },
        value => value,
    };
    match value {
        Value::Integer(integer) => Some(integer.to_string()),
        Value::Float(float) => Some(format!("{float:?}")),
        _ => None,
    }
}

/// The dtype that a rule of a cast reads of a value of the class `class` and of the dtype `full`,
/// as far as the walk knows it: the class where it has one, which says whether an inner dtype is
/// `Null`, `Binary` or a `Struct`, and the dtype in full of a value of no class.
pub(super) fn value_of_a_cast(
    class: Option<Representative>,
    full: Option<&Dtype>,
) -> Option<Dtype> {
    class
        .map(Representative::example_dtype)
        .or_else(|| full.cloned())
}
