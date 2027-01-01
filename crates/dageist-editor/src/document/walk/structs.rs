//! The fields of the structs and the widths of the arrays that an expression holds. The fields of
//! a `List` or an `Array` of `Struct` are those of its inner `Struct`, which the walk carries as it
//! carries those of a `Struct`.

use super::bodies::field_names;
use super::conditions::are_shown_as;
use super::time::Supertype;
use super::{FieldsAt, Operand, WalkedCall, Walker};
use crate::allowed::{Field, Fields, StructArgument, dtype_of_categories, keeps_the_width};
use crate::document::model::admitted_entry;
use dageist_catalog::allowed::table::coerces;
use dageist_catalog::allowed::{Representative, ResultDtype, inner_struct};
use dageist_engine_contract::{Call, Dtype, Expression, Root, Segment, TimeUnit, Value};

/// One value a call of `polars.struct` makes a struct of: the name it writes, its class, the fields
/// it holds where it is a struct, whether it is a numeric literal without an explicit dtype, and
/// the width it has where it is an array whose width is known.
pub(super) struct StructInput {
    pub(super) name: Option<String>,
    pub(super) class: Option<Representative>,
    pub(super) fields: Option<Fields>,
    pub(super) from_literal_without_dtype: bool,
    pub(super) width: Option<usize>,
    /// The dtype in full of a value of no class, where the walk carries it.
    pub(super) dtype: Option<Dtype>,
}

impl StructInput {
    /// The input as the tables are told of it.
    pub(super) fn argument(&self) -> StructArgument<'_> {
        StructArgument::new(self.name.as_deref(), self.class, self.fields.as_ref())
            .literal_without_dtype_if(self.from_literal_without_dtype)
            .with_width(self.width)
            .with_dtype(self.dtype.as_ref())
    }
}

/// The values a call of `polars.struct` makes a struct of, in order, each with the name it is given
/// where it is one of the named values: those that are listed first, then the named ones.
pub(super) fn struct_inputs(root: &Call) -> Vec<(Option<String>, &Expression)> {
    fn expressions_of<'a>(value: &'a Value, found: &mut Vec<&'a Expression>) {
        match value {
            Value::Expression(expression) => found.push(expression),
            Value::List(items) => items.iter().for_each(|item| expressions_of(item, found)),
            _ => {}
        }
    }
    let mut listed = Vec::new();
    if let Some(value) = root.argument("exprs") {
        expressions_of(value, &mut listed);
    }
    let mut inputs: Vec<(Option<String>, &Expression)> = listed
        .into_iter()
        .map(|expression| (None, expression))
        .collect();
    if let Some(Value::Pairs(pairs)) = root.argument("named_exprs") {
        for (key, value) in pairs {
            if let (Value::Columns(names), Value::Expression(expression)) = (key, value)
                && let [name] = names.as_slice()
            {
                inputs.push((Some(name.clone()), expression));
            }
        }
    }
    inputs
}

/// Whether the call of `entry` gives some of the values it follows, of their dtype: one value of
/// them, or a head or a tail.
pub(super) fn gives_the_dtype_it_follows(entry: &str) -> bool {
    matches!(
        entry,
        "Expr.first" | "Expr.item" | "Expr.last" | "Expr.head" | "Expr.tail"
    )
}

/// The dtype that `method` casts to, where it is a cast that names one.
pub(super) fn cast_dtype(method: &Call) -> Option<&Dtype> {
    match (method.entry_id(), method.argument("dtype")) {
        ("Expr.cast", Some(Value::Dtype(dtype))) => Some(dtype.as_dtype()),
        _ => None,
    }
}

/// Whether the dtype that [`carried_after`] gives of `method` is made of the dtype it follows,
/// and so is as exact as that one.
pub(super) fn keeps_the_dtype_in_full(method: &Call) -> bool {
    method.entry_id() == "Expr.implode" || gives_the_dtype_it_follows(method.entry_id())
}

/// Whether `method` changes the name of the value it follows and nothing else. `prefix_fields` and
/// `suffix_fields` change the names in its dtype, and are none of these.
pub(super) fn changes_the_name_only(method: &Call) -> bool {
    matches!(
        method.entry_id(),
        "Expr.alias"
            | "Expr.name.keep"
            | "Expr.name.prefix"
            | "Expr.name.replace"
            | "Expr.name.strip_prefix"
            | "Expr.name.strip_suffix"
            | "Expr.name.suffix"
            | "Expr.name.to_lowercase"
            | "Expr.name.to_uppercase"
    )
}

/// `followed` in the time unit that `method`, a `dt.cast_time_unit`, names: a `Datetime` keeps
/// its time zone.
pub(super) fn in_the_unit_named(method: &Call, followed: Dtype) -> Option<Dtype> {
    let Some(Value::Choice(word)) = method.argument("time_unit") else {
        return None;
    };
    let unit = TimeUnit::from_ascii(word)?;
    match followed {
        Dtype::Datetime(_, zone) => Some(Dtype::Datetime(unit, zone)),
        Dtype::Duration(_) => Some(Dtype::Duration(unit)),
        _ => None,
    }
}

/// The dtype in full of what `method` gives after a value of the dtype `followed`, where the walk
/// carries it: a `List` of what `implode` follows, what a call that gives some of the values
/// follows, and otherwise what the walk says the call gives.
pub(super) fn carried_after(
    method: &Call,
    followed: Option<Dtype>,
    walked_call: &WalkedCall,
) -> Option<Dtype> {
    match method.entry_id() {
        "Expr.implode" => followed.map(|dtype| Dtype::List(Box::new(dtype))),
        entry if gives_the_dtype_it_follows(entry) => followed,
        _ => walked_call
            .verdict()?
            .allowance()?
            .result()?
            .dtype()
            .cloned(),
    }
}

/// The width of the array the expression gives after `method`, a call that follows one of the
/// width `before`: the same where the call gives an array of that width, as sorting and reversing
/// one does, and none where it gives anything else or an array of another width.
pub(super) fn width_after(
    method: &Call,
    before: Option<usize>,
    walked_call: &WalkedCall,
) -> Option<usize> {
    let result = walked_call.verdict()?.allowance()?.result()?;
    (matches!(result.class(), Some(Representative::Array(_))) && keeps_the_width(method.entry_id()))
        .then_some(before)
        .flatten()
}

impl Walker<'_> {
    /// The fields the walk holds, which a handle points to: held once however often they are met.
    pub(super) fn hold(&mut self, fields: Fields) -> FieldsAt {
        let at = self
            .fieldsets
            .iter()
            .position(|held| *held == fields)
            .unwrap_or_else(|| {
                self.fieldsets.push(fields);
                self.fieldsets.len() - 1
            });
        FieldsAt(at)
    }

    /// The fields of the struct the expression has after a call whose standing is `walked_call`,
    /// where the call gave a struct, or a list or an array of structs, and the tables and the
    /// rules know its fields, or the dtype that the walk tells of a list or an array says them.
    pub(super) fn fields_after(&mut self, walked_call: &WalkedCall) -> Option<FieldsAt> {
        let allowance = walked_call.verdict()?.allowance()?;
        let fields = allowance.fields().cloned().or_else(|| {
            allowance
                .result()?
                .dtype()
                .and_then(inner_struct)
                .and_then(Fields::of_dtype)
        })?;
        Some(self.hold(fields))
    }

    /// The `Struct` of the fields `fields`, where the walk knows the dtype or the class of every
    /// one of them, so that a field of a class alone keeps it where the struct is read again.
    fn struct_of_classes(&self, fields: Option<FieldsAt>) -> Option<Dtype> {
        let fields = &self.fieldsets[fields?.0];
        (!fields.is_empty()
            && fields
                .clone()
                .into_iter()
                .all(|field| field.dtype().is_some() || field.class().is_some()))
        .then(|| fields.dtype())
    }

    /// The `Struct` of the fields `fields`, where the walk knows every one of them. A struct whose
    /// fields the walk reads as none may be one whose fields Polars reads from the rows, as
    /// `list.to_struct` without names makes.
    pub(super) fn struct_of(&self, fields: Option<FieldsAt>) -> Option<Dtype> {
        let fields = &self.fieldsets[fields?.0];
        (!fields.is_empty()
            && fields
                .clone()
                .into_iter()
                .all(|field| field.dtype().is_some()))
        .then(|| fields.dtype())
    }

    /// What a function that gathers its expressions gives, or `repeat` of its value, with the
    /// fields of the `Struct` values that it is given, where the tables say a `List` or an
    /// `Array` of `Struct` whose fields they do not: those of the values that hold a `Struct`,
    /// where every one has the same known fields and every other value is a null. `None`
    /// otherwise, and where the walk tells the dtype.
    pub(super) fn with_the_fields_gathered(
        &self,
        root: &Call,
        arguments: &[(String, Operand)],
        result: Option<&ResultDtype>,
    ) -> Option<ResultDtype> {
        let result = result?;
        let class = result.class().filter(|class| class.is_of_structs())?;
        let repeats = root.entry_id() == "polars.repeat";
        if result.dtype().is_some() || !(repeats || coerces(root.entry_id())) {
            return None;
        }
        let mut shared: Option<FieldsAt> = None;
        for (_, operand) in arguments
            .iter()
            .filter(|(name, _)| !repeats || name == "value")
        {
            match operand.dtype {
                Some(Representative::Null) => {}
                Some(held) if held.holds_a_struct() => {
                    let fields = operand.fields?;
                    let first = shared.unwrap_or(fields);
                    if !self.fieldsets[first.0].are_shown_as(&self.fieldsets[fields.0]) {
                        return None;
                    }
                    shared = Some(fields);
                }
                _ => return None,
            }
        }
        let fields = self.struct_of_classes(shared)?;
        let width = matches!(class, Representative::Array(_))
            .then(|| Supertype::of(root.entry_id(), Some(result), arguments)?.width)
            .flatten();
        Some(result.clone().with_element_struct(Some(&fields), width))
    }

    /// The dtype of a value that is a `List` or an `Array` of `Struct`, of the class `class` or
    /// of the dtype `carried`, for the rules that read no field of it: its fields are the ones
    /// the tables measured where the walk carries no dtype, and no result of the walk holds them.
    pub(super) fn nested_structs_of(
        &self,
        class: Option<Representative>,
        carried: Option<&Dtype>,
    ) -> Option<Dtype> {
        carried
            .filter(|dtype| inner_struct(dtype).is_some())
            .cloned()
            .or_else(|| {
                class
                    .filter(|class| class.is_of_structs())
                    .map(Representative::example_dtype)
            })
    }

    /// What a call of `polars.struct` is made of, one for each value in order: the name it is
    /// written under, its class, and the fields it has where it is a struct. The operands are all
    /// those of the call: `Walker::arguments` gives the operands in the order of the parameters,
    /// the listed ones first. Each is paired with its value by position, the listed ones first, as
    /// Python makes them in; a value that gives no expression is left out.
    pub(super) fn struct_inputs_made(
        &self,
        root: &Call,
        operands: &[(String, Operand)],
    ) -> Vec<StructInput> {
        // The fields of the running sum of the values of each row are named as the values are, and
        // are of the dtype that the sum has, which the tables say and the fields here do not.
        let sums = root.entry_id() == "polars.cum_sum_horizontal";
        if root.entry_id() != "polars.struct" && !sums && !admitted_entry(root).takes_struct_items()
        {
            return Vec::new();
        }
        let listed = operands.iter().filter(|(name, _)| name == "exprs");
        let named = operands.iter().filter(|(name, _)| name == "named_exprs");
        struct_inputs(root)
            .into_iter()
            .zip(listed.chain(named))
            // What gives no expression is left out of the values the struct is made of.
            .filter(|(_, (_, operand))| !operand.gives_none)
            .map(|((name, _), (_, operand))| StructInput {
                name: name.or_else(|| operand.name.map(|at| self.names[at.0].clone())),
                class: operand.dtype.filter(|_| !sums),
                fields: operand
                    .fields
                    .map(|at| self.fieldsets[at.0].clone())
                    .filter(|_| !sums),
                from_literal_without_dtype: !sums
                    && (operand.literal_without_dtype.is_some() || operand.dynamic),
                width: operand.width.filter(|_| !sums),
                // The dtype in full where the walk follows it exactly, and that of the categories
                // it knows. A literal without an explicit dtype takes the dtype of what it is
                // combined with, which this is not.
                dtype: {
                    let open = operand.literal_without_dtype.is_some() || operand.dynamic;
                    operand
                        .exact
                        .filter(|_| !open)
                        .map(|at| self.fulls[at.0].clone())
                        .or_else(|| {
                            let categories = self.categories_at(operand.categories)?;
                            dtype_of_categories(operand.dtype?, categories, operand.width)
                        })
                        .filter(|_| !sums)
                },
            })
            .collect()
    }

    /// What the items of `method`, a `struct.eval` or a `struct.with_fields` that follows a struct
    /// of the fields `followed`, write, in order: what `polars.struct` would be made of, but
    /// that `field` of several names alone writes a field of each.
    pub(super) fn struct_items_made(
        &self,
        method: &Call,
        operands: &[(String, Operand)],
        followed: Option<&Fields>,
    ) -> Vec<StructInput> {
        let made = self.struct_inputs_made(method, operands);
        let items: Vec<(&Expression, &Operand)> = struct_inputs(method)
            .into_iter()
            .map(|(_, item)| item)
            // `Walker::arguments` gives the operands in the order of the parameters, the listed
            // ones first.
            .zip(operands)
            .filter(|(_, (_, operand))| !operand.gives_none)
            .map(|(item, (_, operand))| (item, operand))
            .collect();
        made.into_iter()
            .zip(items)
            .flat_map(|(input, (item, _))| {
                let names = match item.root() {
                    Root::Call(root) if item.methods().is_empty() && input.name.is_none() => {
                        field_names(root)
                    }
                    _ => Vec::new(),
                };
                if names.len() < 2 {
                    return vec![input];
                }
                names
                    .into_iter()
                    .map(|name| {
                        let field = followed.and_then(|fields| fields.get(name));
                        StructInput {
                            name: Some(name.to_owned()),
                            class: field.and_then(Field::class),
                            fields: field.and_then(|field| Fields::held_by(field.dtype()?)),
                            from_literal_without_dtype: field
                                .is_some_and(Field::is_from_literal_without_dtype),
                            width: field.and_then(Field::width),
                            dtype: field.and_then(Field::dtype).cloned(),
                        }
                    })
                    .collect()
            })
            .collect()
    }

    /// How many other expressions stand beside the one being walked in the list of items it is one
    /// of: the other predicates and constraints of a filter, where it is an item of one.
    pub(super) fn siblings_of_the_item(&self) -> usize {
        // The predicates of a `having` are combined as a filter's are.
        if let Some(Segment::Method(at)) = self.path.first()
            && let Some(method) = self.methods.get(*at)
            && method.entry_id() == "LazyGroupBy.having"
            && matches!(
                self.path.get(1),
                Some(Segment::Parameter(name)) if name == "predicates"
            )
        {
            return match method.argument("predicates") {
                Some(Value::List(items)) => items.len().saturating_sub(1),
                _ => 0,
            };
        }
        if !matches!(
            self.step.entry_id(),
            "LazyFrame.filter" | "LazyFrame.remove"
        ) {
            return 0;
        }
        if !matches!(
            self.path.first(),
            Some(Segment::Parameter(name)) if name == "predicates" || name == "constraints"
        ) {
            return 0;
        }
        let items = |name: &str| match self.step.argument(name) {
            Some(Value::List(items)) => items.len(),
            Some(Value::Pairs(pairs)) => pairs.len(),
            _ => 0,
        };
        (items("predicates") + items("constraints")).saturating_sub(1)
    }

    /// The fields of the struct an operand is, where it is one whose fields the walk knows.
    pub(super) fn fields_of(&self, operand: Option<&Operand>) -> Option<Fields> {
        operand
            .and_then(|operand| operand.fields)
            .map(|at| self.fieldsets[at.0].clone())
    }

    /// Why what a function that finds the supertype of its expressions gives is not known of
    /// `arguments`, where the pairs of the tables do not say it: three expressions or more of
    /// different classes, whose supertype Polars finds one after another, casting each to the last,
    /// and arrays or structs whose width or fields are not all one that is known, which the tables
    /// write as one.
    pub(super) fn supertype_not_known(
        &self,
        function: &str,
        arguments: &[(String, Operand)],
    ) -> Option<&'static str> {
        // The values gathered into an array are of one dtype, an array holding it or not, and
        // arrays of any widths are gathered into one as wide as all of them: the class that
        // decides their supertype is the element's.
        let gathering = function == "polars.concat_arr";
        // What `list` collects is a list of the supertype, which for arrays of two widths is a list
        // of lists, whatever the widths are.
        let collecting = function == "polars.list";
        let classes: Vec<Representative> = arguments
            .iter()
            .filter_map(|(_, operand)| operand.dtype)
            .map(|class| match class {
                Representative::Array(inner) if gathering => inner.class(),
                other => other,
            })
            .collect();
        if classes.len() > 2 && classes.iter().any(|class| *class != classes[0]) {
            return Some(
                "the supertype of three or more expressions of different dtypes is not known",
            );
        }
        let widths: Vec<Option<usize>> = arguments
            .iter()
            .filter(|(_, operand)| matches!(operand.dtype, Some(Representative::Array(_))))
            .map(|(_, operand)| operand.width)
            .collect();
        if widths.len() > 1
            && !gathering
            && !collecting
            && !widths
                .iter()
                .all(|width| width.is_some() && *width == widths[0])
        {
            return Some("the width of the supertype of `Array`s of different widths is not known");
        }
        let fields: Vec<Option<Fields>> = arguments
            .iter()
            .filter(|(_, operand)| operand.dtype.is_some_and(Representative::holds_a_struct))
            .map(|(_, operand)| self.fields_of(Some(operand)))
            .collect();
        if fields.len() > 1 && !fields.iter().all(|held| are_shown_as(&fields[0], held)) {
            return Some(
                "the fields of the supertype of `Struct`s with different fields are not known",
            );
        }
        None
    }

    /// The precision and the scale of the decimal a root gives, where its arguments decide
    /// them.
    pub(super) fn root_decimal(&self, root: &Call) -> Option<(usize, usize)> {
        match self.root_dtype(root)?.as_ref() {
            Dtype::Decimal(precision, scale) => Some((*precision, *scale)),
            _ => None,
        }
    }

    /// The width of the array a root gives, where its arguments decide it.
    pub(super) fn root_width(&self, root: &Call) -> Option<usize> {
        match self.root_dtype(root)?.as_ref() {
            Dtype::Array(_, width) => Some(*width),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::allowed::{Allowance, Verdict};
    use dageist_catalog::allowed::ResultDtype;

    #[test]
    fn an_array_keeps_its_width_through_a_call_that_gives_its_values() {
        let array = Dtype::Array(Box::new(Dtype::Boolean), 2);
        let gives = |result: &Dtype| WalkedCall {
            follows: None,
            verdict: Some(Verdict::Allowed(Allowance::of_an_element(Some(
                ResultDtype::of_dtype(result.clone()),
            )))),
        };
        let method = |entry: &'static str| Call::from_parts(entry, Vec::new());
        for (entry, width) in [
            ("Expr.sort", Some(3)),
            ("Expr.reshape", None),
            ("Expr.cast", None),
        ] {
            assert_eq!(
                width_after(&method(entry), Some(3), &gives(&array)),
                width,
                "{entry}"
            );
        }
        assert_eq!(
            width_after(&method("Expr.sort"), Some(3), &gives(&Dtype::Int64)),
            None
        );
    }
}
