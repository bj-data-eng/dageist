//! The categories of the `Categorical` and `Enum` values that an expression holds, and the string
//! literals that Polars casts to them.
//!
//! The tables hold one class for every `Categorical` and one for every `Enum`, measured on one set
//! of categories with the values of a column, so what the categories and a string literal decide is
//! worked out here: the categories are carried beside the class through the calls, as the time zone
//! of a `Datetime` is, and a value of another class is told them by the result of its call. A
//! string literal is carried as far as Polars keeps it a literal: through `alias`, the `name`
//! methods and a `cast` to `String`, and no further.
//!
//! The categories of what a call gives are those of the values Polars decides them by, and of no
//! other: the dtype the call is given, the field of a `Struct` it reads, the values it puts in one
//! dtype, or the value it follows. Where the walk does not know those, it says so. A value holds
//! categories only where the dtype the walk tells for it holds them.

use super::conditions::{Branch, Gives, fold_categories, is_string_like};
use super::literals::cast_literal;
use super::{CategoriesAt, Cur, FieldsAt, Operand, StringAt, Valued, WalkedCall, Walker};
use crate::allowed::{Fields, Verdict};
use crate::document::model::admitted_entry;
use dageist_catalog::allowed::{
    Inner, Representative, ResultDtype, casts_a_literal_to_the_enum, categorical_of,
    clash_in_order, clash_of, combines_among_themselves, combines_with_the_receiver,
    fills_with_a_string, forbids_no_category, gives_the_dtype_of_its_values, gives_the_values_of,
    holds_categories,
};
use dageist_engine_contract::{
    Call, Dtype, EngineError, InputLiteral, Root, Rule, ScalarValue, Segment, Value,
};

/// A string literal that an expression holds: its strings, a null as none, where the document
/// writes them, and `None` for a connected value or list, whose strings it does not.
pub(super) type Written = Option<Vec<String>>;

/// What a call gives, where the walk knows the categories it gives: `result` with `categories`.
/// Where it knows none, `result` as it is, which holds the categories that a value or a dtype
/// that the call names holds, and no other: the tables give none.
pub(super) fn categorical_result(result: &ResultDtype, categories: Option<&Dtype>) -> ResultDtype {
    categories.map_or_else(
        || result.clone(),
        |categories| result.with_known_categories(categories),
    )
}

/// The categories a chain without `otherwise` holds, whose dtype no call tells: `categories`, and
/// none where the class of what it gives is not known or holds none, as the `String` that an
/// `Enum` and a `String` column are put in does.
pub(super) fn held_by_the_class(
    class: Option<Representative>,
    categories: Option<CategoriesAt>,
) -> Option<CategoriesAt> {
    categories.filter(|_| class.is_some_and(Representative::holds_categories))
}

/// The strings the list `items` writes, a null as none, or `None` where it holds another value.
fn strings_of_list(items: &[Value]) -> Option<Vec<String>> {
    items
        .iter()
        .filter(|item| !matches!(item, Value::Boolean(None)))
        .map(|item| match item {
            Value::String(value) => Some(value.clone()),
            _ => None,
        })
        .collect()
}

/// The categories of the first of `sources` that holds any, each with the class of its value:
/// `None` where one before it is of a class that holds categories the walk does not know, or of a
/// class the walk does not know.
fn first_of(
    sources: impl IntoIterator<Item = (Option<Representative>, Option<CategoriesAt>)>,
) -> Option<CategoriesAt> {
    for (class, categories) in sources {
        if categories.is_some() {
            return categories;
        }
        if class.is_none_or(Representative::holds_categories) {
            return None;
        }
    }
    None
}

/// The values of the parameters `parameters` among `arguments`, in their order.
fn sources_of<'a>(
    parameters: &'a [&str],
    arguments: &'a [(String, Operand)],
) -> impl Iterator<Item = (Option<Representative>, Option<CategoriesAt>)> + 'a {
    arguments
        .iter()
        .filter(|(name, _)| parameters.contains(&name.as_str()))
        .map(|(_, operand)| (operand.dtype, operand.categories))
}

/// Whether a value of `class` holds an `Enum`.
fn holds_an_enum(class: Representative) -> bool {
    matches!(
        class,
        Representative::Enum
            | Representative::List(Inner::Enum)
            | Representative::Array(Inner::Enum)
    )
}

/// Whether the call keeps a string literal it follows a literal to Polars.
fn keeps_a_string_literal(method: &Call) -> bool {
    match method.entry_id() {
        "Expr.alias" => true,
        "Expr.cast" => matches!(
            method.argument("dtype"),
            Some(Value::Dtype(dtype)) if *dtype.as_dtype() == Dtype::String
        ),
        entry => entry.starts_with("Expr.name."),
    }
}

impl Walker<'_> {
    /// Holds the categories of `dtype`, once, where it holds any.
    pub(super) fn hold_categories(&mut self, dtype: &Dtype) -> Option<CategoriesAt> {
        let categories = categorical_of(dtype)?;
        let at = self
            .categoricals
            .iter()
            .position(|held| held == categories)
            .unwrap_or_else(|| {
                self.categoricals.push(categories.clone());
                self.categoricals.len() - 1
            });
        Some(CategoriesAt(at))
    }

    /// The categories held at `at`, where there are any.
    pub(super) fn categories_at(&self, at: Option<CategoriesAt>) -> Option<&Dtype> {
        at.map(|at| &self.categoricals[at.0])
    }

    /// The string literal held at `at`, where there is one.
    pub(super) fn string_at(&self, at: Option<StringAt>) -> Option<&Written> {
        at.map(|at| &self.strings[at.0])
    }

    fn hold_string(&mut self, written: Written) -> StringAt {
        self.strings.push(written);
        StringAt(self.strings.len() - 1)
    }

    /// The strings of the string literal that `root` is, where it is one: `polars.lit` of a
    /// string, of a null given `String`, or of a list of strings, with a dtype of them or none; or
    /// of a number or a Boolean given `String`, whose string the engine is asked to cast it to.
    fn strings_of_literal(&self, root: &Call) -> Result<Option<Vec<String>>, EngineError> {
        if root.entry_id() != "polars.lit" {
            return Ok(None);
        }
        let dtype = match root.argument("dtype") {
            Some(Value::Dtype(dtype)) => Some(dtype),
            _ => None,
        };
        let string = |dtype: &Dtype| *dtype == Dtype::String;
        let Some(value) = root.argument("value") else {
            return Ok(None);
        };
        Ok(match (value, dtype) {
            (Value::String(value), dtype)
                if dtype.is_none_or(|dtype| string(dtype.as_dtype())) =>
            {
                Some(vec![value.clone()])
            }
            (Value::Boolean(None), Some(dtype)) if string(dtype.as_dtype()) => Some(Vec::new()),
            (Value::Boolean(_) | Value::Integer(_) | Value::Float(_), Some(dtype))
                if string(dtype.as_dtype()) =>
            {
                // A number that the engine casts to no string is refused where the literal is
                // built.
                Some(
                    match cast_literal(value, dtype, self.questions)?
                        .as_ref()
                        .map(dageist_engine_contract::Scalar::value)
                    {
                        Some(ScalarValue::String(cast)) => vec![cast.clone()],
                        _ => Vec::new(),
                    },
                )
            }
            (Value::List(items), dtype)
                if dtype.is_none_or(|dtype| {
                    matches!(dtype.as_dtype(), Dtype::List(inner) if **inner == Dtype::String)
                }) =>
            {
                strings_of_list(items).filter(|strings| !strings.is_empty() || dtype.is_some())
            }
            _ => None,
        })
    }

    /// The string literal the root of an expression is, where it is one.
    pub(super) fn root_string(&mut self, root: &Root) -> Result<Option<StringAt>, EngineError> {
        let written = match root {
            Root::Call(root) => self.strings_of_literal(root)?.map(Some),
            Root::Input(name) => match self.inputs.literal(name) {
                Some(InputLiteral::Value(Dtype::String) | InputLiteral::List(Dtype::String)) => {
                    Some(None)
                }
                _ => None,
            },
            Root::Hole => None,
        };
        Ok(written.map(|written| self.hold_string(written)))
    }

    /// The string literal the expression is after `method`, which follows `before`.
    pub(super) fn string_after(method: &Call, before: Option<StringAt>) -> Option<StringAt> {
        before.filter(|_| keeps_a_string_literal(method))
    }

    /// The categories the root of an expression is offered to tell: those of the dtype it reads or
    /// is given, and those of the values it puts in one dtype or repeats. The value holds those of
    /// the dtype that the walk then tells ([`categories_of_value`](Self::categories_of_value)).
    pub(super) fn root_categories(
        &mut self,
        root: &Root,
        arguments: &[(String, Operand)],
    ) -> Option<CategoriesAt> {
        let dtype = match root {
            Root::Call(root) => self.root_dtype(root).map(|dtype| dtype.into_owned()),
            Root::Input(name) => match self.inputs.literal(name) {
                Some(InputLiteral::Value(dtype) | InputLiteral::List(dtype)) => Some(dtype.clone()),
                None => None,
            },
            Root::Hole => None,
        };
        if let Some(dtype) = dtype {
            return self.hold_categories(&dtype);
        }
        match root {
            Root::Call(root) if gives_the_dtype_of_its_values(root.entry_id()) => first_of(
                arguments
                    .iter()
                    .map(|(_, operand)| (operand.dtype, operand.categories)),
            ),
            Root::Call(root) if root.entry_id() == "polars.repeat" => {
                first_of(sources_of(&["value"], arguments))
            }
            _ => None,
        }
    }

    /// The categories `method` gives after a value of the class `receiver` and the categories
    /// `before`: those of values the walk follows, or of the dtype the call is given, and `None`
    /// where it does not know them.
    pub(super) fn categories_after(
        &mut self,
        method: &Call,
        receiver: Option<Representative>,
        before: Option<CategoriesAt>,
        arguments: &[(String, Operand)],
    ) -> Option<CategoriesAt> {
        let given = |name: &str| match method.argument(name) {
            Some(Value::Dtype(dtype)) => Some(dtype.as_dtype().clone()),
            _ => None,
        };
        match method.entry_id() {
            // The bins are those of the labels, which the walk tells, and the breakpoints of a
            // `Struct` hold the categories of the column in its fields.
            "Expr.bin_intervals" | "Expr.bin_quantiles" | "Expr.bin_ranks" => None,
            "Expr.cast" | "Expr.cat.to" | "Expr.str.json_decode" => {
                given("dtype").and_then(|dtype| self.hold_categories(&dtype))
            }
            // Each value a strict replacement gives is cast to the dtype it is given, and is
            // otherwise of the supertype of `new` and `default`.
            "Expr.replace_strict" => match given("return_dtype") {
                Some(dtype) => self.hold_categories(&dtype),
                None => first_of(sources_of(&["new", "default"], arguments)),
            },
            entry => first_of(
                std::iter::once((receiver, before))
                    .chain(sources_of(gives_the_values_of(entry), arguments)),
            ),
        }
    }

    /// The `Categorical` or `Enum` held at `categories`, or the `Struct` or the list of structs
    /// that `fields` and `carried` say, where that holds categories: what a value holds by which
    /// its categories are told apart from another's.
    pub(super) fn held_categories(
        &self,
        categories: Option<CategoriesAt>,
        fields: Option<FieldsAt>,
        carried: Option<&Dtype>,
    ) -> Option<Dtype> {
        self.categories_at(categories).cloned().or_else(|| {
            fields
                .map(|at| self.fieldsets[at.0].dtype())
                .or_else(|| carried.cloned())
                .filter(holds_categories)
        })
    }

    /// The categories `operand` holds, as [`held_categories`](Self::held_categories) reads them.
    pub(super) fn held_by(&self, operand: &Operand) -> Option<Dtype> {
        self.held_categories(
            operand.categories,
            operand.fields,
            operand.full.or(operand.carried).map(|at| &self.fulls[at.0]),
        )
    }

    /// The first clash of the categories of `operands`, taken in the order in which Polars puts
    /// their values in one dtype, in the words of its rule.
    fn clash_among<'a>(
        &self,
        operands: impl Iterator<Item = &'a Operand>,
    ) -> Option<(Rule, String)> {
        let held: Vec<Dtype> = operands
            .filter_map(|operand| {
                let strings = matches!(
                    operand.dtype,
                    Some(Representative::String | Representative::List(Inner::String))
                );
                self.held_by(operand).or(strings.then_some(Dtype::String))
            })
            .collect();
        clash_in_order(&held).map(|(_, clash)| clash)
    }

    /// Refuses a join whose keys are `Categorical` or `Enum` values of other categories, which
    /// Polars matches no value of: a key of one name in both tables, or a key expression of each
    /// side, in order. `found` are the expressions of the step, by the parameter that holds each.
    pub(super) fn join_categories(&mut self, found: &[(String, Operand)]) {
        let parameters: &[(&str, &str)] = match self.step.entry_id() {
            "LazyFrame.join" | "LazyFrame.join_asof" => &[("on", "on"), ("left_on", "right_on")],
            _ => return,
        };
        let Some(other) = self.other.clone() else {
            return;
        };
        let operands = |name: &str| {
            found
                .iter()
                .filter(|(held, _)| held == name)
                .map(|(_, operand)| *operand)
                .collect::<Vec<_>>()
        };
        for (left, right) in parameters {
            let left_names = self.written_names(left).unwrap_or_default();
            let right_names = self.written_names(right).unwrap_or_default();
            let named = left_names
                .iter()
                .zip(&right_names)
                .find_map(|(one, two)| clash_of(self.source.get(one)?, other.get(two)?));
            let of_right = if *left == "on" {
                self.ons_of_other.clone()
            } else {
                operands(right)
            };
            let written = operands(left)
                .iter()
                .zip(&of_right)
                .find_map(|(one, two)| clash_of(&self.held_by(one)?, &self.held_by(two)?));
            if let Some(clash) = named.or(written) {
                self.refuse_rule(vec![Segment::Parameter((*right).to_owned())], clash);
                return;
            }
        }
    }

    /// What a strict replacement gives where one of `new` and `default` is a `String` and the other
    /// a `Categorical` or an `Enum`: Polars casts neither to the other's dtype and gives their
    /// supertype, a `String`. The categorical one is judged as a `String` of its nesting.
    pub(super) fn strings_of_a_strict_replacement(
        &self,
        method: &Call,
        arguments: &mut [(String, Operand)],
    ) {
        // Given a `return_dtype`, each value is cast to it and they meet in no supertype.
        if method.entry_id() != "Expr.replace_strict" || method.argument("return_dtype").is_some() {
            return;
        }
        let of = |name: &str| {
            arguments
                .iter()
                .find(|(held, _)| held == name)
                .and_then(|(_, operand)| operand.dtype)
        };
        let (new, default) = (of("new"), of("default"));
        let categorical = if is_string_like(new, default) {
            "default"
        } else if is_string_like(default, new) {
            "new"
        } else {
            return;
        };
        let string = if categorical == "new" { default } else { new };
        for (name, operand) in arguments {
            if name == categorical {
                operand.dtype = string;
                operand.categories = None;
            }
        }
    }

    /// Gives each string literal among `arguments` the class of the `Categorical` or `Enum` it is
    /// beside where Polars casts it to that dtype as the tables measured a column of it: the fill
    /// of `fill_null` and `shift`, the values `coalesce` takes after a first categorical or enum,
    /// every value of `sum_horizontal`, and the other list of the set methods. `receiver` is the
    /// class of the value a method follows. The tables were measured with a `String` column there,
    /// which Polars casts no value of, and gives another dtype than it plans.
    pub(super) fn adapt_string_literals(
        &self,
        entry: &str,
        receiver: Option<Representative>,
        arguments: &mut [(String, Operand)],
    ) {
        let categorical =
            |class: Option<Representative>| class.filter(|class| class.holds_categories());
        let beside = match entry {
            "Expr.fill_null"
            | "Expr.shift"
            | "Expr.list.set_union"
            | "Expr.list.set_intersection"
            | "Expr.list.set_difference"
            | "Expr.list.set_symmetric_difference" => categorical(receiver),
            // Both bounds are compared with the value, and both values a strict replacement
            // gives are put in one dtype.
            "Expr.is_between" => arguments
                .iter()
                .find_map(|(_, operand)| categorical(operand.dtype)),
            // Polars gives an `Enum` for a literal beside it of two values alone, and a `String`
            // of more.
            "polars.coalesce" => {
                categorical(arguments.first().and_then(|(_, operand)| operand.dtype))
                    .filter(|class| arguments.len() == 2 || !holds_an_enum(*class))
            }
            "polars.sum_horizontal" => arguments
                .iter()
                .find_map(|(_, operand)| categorical(operand.dtype)),
            _ => None,
        };
        let Some(beside) = beside else {
            return;
        };
        let adapted: &[&str] = match entry {
            "Expr.fill_null" => &["value"],
            "Expr.shift" => &["fill_value"],
            "Expr.is_between" => &["lower_bound", "upper_bound"],
            "polars.coalesce" | "polars.sum_horizontal" => &["exprs", "more_exprs"],
            _ => &["other"],
        };
        for (name, operand) in arguments {
            if adapted.contains(&name.as_str())
                && operand.string.is_some()
                && is_string_like(operand.dtype, Some(beside))
            {
                operand.dtype = Some(beside);
            }
        }
    }

    /// What [`fold_categories`] says of the values of a condition, each with the categories and the
    /// string literal it holds.
    pub(super) fn folded(
        &self,
        values: &[Valued],
        read: &[(Option<CategoriesAt>, Option<StringAt>)],
        structs: &[Option<Fields>],
        has_otherwise: bool,
    ) -> Option<Gives> {
        let held: Vec<Option<Dtype>> = read
            .iter()
            .zip(structs)
            .map(|((categories, _), fields)| {
                self.categories_at(*categories)
                    .cloned()
                    .or_else(|| fields.as_ref().map(Fields::dtype).filter(holds_categories))
            })
            .collect();
        let branches: Vec<Branch<'_>> = values
            .iter()
            .zip(read)
            .zip(&held)
            .map(|(((class, _), (_, string)), categories)| Branch {
                class: *class,
                categories: categories.as_ref(),
                literal: self.string_at(*string),
            })
            .collect();
        fold_categories(&branches, has_otherwise)
    }

    /// Says the list `implode` gives of a `Struct` that holds categories, whose fields are those
    /// that `fields` or `carried` say: the tables give a list of the `Struct` they measured.
    pub(super) fn told_imploded_struct(
        &self,
        method: &Call,
        walked_call: &mut WalkedCall,
        fields: Option<FieldsAt>,
        carried: Option<&Dtype>,
    ) {
        if method.entry_id() != "Expr.implode" {
            return;
        }
        let held = self
            .held_categories(None, fields, carried)
            .filter(|dtype| matches!(dtype, Dtype::Struct(_)));
        if let Some(held) = held
            && let Some(Verdict::Allowed(allowance)) = walked_call.verdict.as_mut()
        {
            let result = ResultDtype::of_dtype(Dtype::List(Box::new(held)));
            *allowance = allowance.clone().with_result_dtype(result);
        }
    }

    /// Says the categories `categories` of what a call gives in its result, where the walk tells
    /// one.
    pub(super) fn told_categories(
        &self,
        walked_call: &mut WalkedCall,
        categories: Option<CategoriesAt>,
    ) {
        if let Some(Verdict::Allowed(allowance)) = walked_call.verdict.as_mut()
            && let Some(result) = allowance.result()
        {
            let result = categorical_result(result, self.categories_at(categories));
            *allowance = allowance.clone().with_result_dtype(result);
        }
    }

    /// The categories of the value `cur` that the call `walked_call` gives: those of the dtype
    /// that its result tells, inside every `List` and `Array` of it, whatever its class. A value
    /// takes its categories here; those of a `Struct` are in its fields, those of a chain without
    /// `otherwise` come from its values ([`held_by_the_class`]), and those of the columns that
    /// `exclude` leaves from the table.
    pub(super) fn categories_of_value(
        &mut self,
        cur: &Cur,
        walked_call: Option<&WalkedCall>,
    ) -> Option<CategoriesAt> {
        let Cur::Value { .. } = cur else {
            return None;
        };
        let dtype = walked_call?
            .verdict()?
            .allowance()?
            .result()?
            .dtype()?
            .clone();
        self.hold_categories(&dtype)
    }

    /// Why the root function `root` is refused for the categories of its arguments, for a string
    /// literal among them beside an `Enum` that it fills, or for one that it casts to an `Enum`.
    pub(super) fn categories_of_function_refused(
        &self,
        root: &Call,
        arguments: &[(String, Operand)],
    ) -> Option<(Rule, String)> {
        let entry = root.entry_id();
        if let ("polars.lit", Some(Value::Dtype(dtype))) = (entry, root.argument("dtype"))
            && let Some(Dtype::Enum(categories)) = categorical_of(dtype.as_dtype())
        {
            let written = match root.argument("value") {
                Some(Value::String(value)) => Some(vec![value.clone()]),
                Some(Value::List(items)) => strings_of_list(items),
                _ => None,
            };
            return forbids_no_category(categories, &written?);
        }
        if !combines_among_themselves(entry) {
            return None;
        }
        if let Some(clash) = self.clash_among(arguments.iter().map(|(_, operand)| operand)) {
            return Some(clash);
        }
        let an_enum = arguments.iter().any(|(_, operand)| {
            matches!(self.categories_at(operand.categories), Some(Dtype::Enum(_)))
        });
        // Polars plans a `String` and gives the `Enum` of an `Enum` and a literal alone.
        (an_enum
            && arguments.len() == 2
            && arguments.iter().any(|(name, operand)| {
                operand.string.is_some() && fills_with_a_string(entry, name, false)
            }))
        .then(|| {
            (
                Rule::EnumFillTakesNoStringLiteral,
                format!("`{}` of an `Enum` is given a `String` literal", entry),
            )
        })
    }

    /// Why the method `method`, which follows a value that holds the categories `receiver_held`,
    /// that is the string literal `literal` and of the class `class`, is refused for the
    /// categories or the string literals of the call.
    pub(super) fn categories_refused(
        &self,
        method: &Call,
        arguments: &[(String, Operand)],
        receiver_held: Option<&Dtype>,
        literal: Option<StringAt>,
        class: Option<Representative>,
    ) -> Option<(Rule, String)> {
        let entry = admitted_entry(method);
        let id = entry.id().as_str();
        let receiver = receiver_held.and_then(categorical_of);
        let literal = self.string_at(literal);
        for (name, operand) in arguments {
            if combines_with_the_receiver(entry, name)
                && let Some(receiver) = receiver_held
                && let Some(argument) = self.held_by(operand)
                && let Some(clash) = clash_of(receiver, &argument)
            {
                return Some(clash);
            }
        }
        // The dtype that the call casts the values it gives to, where it is given one.
        let cast_to = |parameter: &str| match method.argument(parameter) {
            Some(Value::Dtype(dtype)) => match categorical_of(dtype.as_dtype()) {
                Some(Dtype::Enum(categories)) => Some(categories),
                _ => None,
            },
            _ => None,
        };
        if id == "Expr.replace_strict" {
            let replaced = arguments
                .iter()
                .filter(|(name, _)| name == "new" || name == "default");
            if method.argument("return_dtype").is_none() {
                if let Some(clash) = self.clash_among(replaced.map(|(_, operand)| operand)) {
                    return Some(clash);
                }
            } else if let Some(categories) = cast_to("return_dtype")
                && let Some(refused) = replaced
                    .filter_map(|(_, operand)| self.string_at(operand.string)?.as_ref())
                    .find_map(|written| forbids_no_category(categories, written))
            {
                return Some(refused);
            }
        }
        // A cast that is strict refuses a string literal that is no category.
        if id == "Expr.cast"
            && !matches!(method.argument("strict"), Some(Value::Boolean(Some(false))))
            && let Some(categories) = cast_to("dtype")
            && let Some(Some(written)) = literal
            && let Some(refused) = forbids_no_category(categories, written)
        {
            return Some(refused);
        }
        let shift_of_a_list = matches!(
            class,
            Some(Representative::List(_) | Representative::Array(_))
        );
        for (name, operand) in arguments {
            // A string literal given to a call that follows an `Enum`.
            if let Some(Dtype::Enum(categories)) = receiver
                && let Some(written) = self.string_at(operand.string)
            {
                let of_a_list = shift_of_a_list
                    && matches!(method.argument(name), Some(Value::Expression(expression))
                        if matches!(expression.root(), Root::Call(root)
                            if matches!(root.argument("value"), Some(Value::List(_)))));
                if fills_with_a_string(id, name, of_a_list) {
                    return Some((
                        Rule::EnumFillTakesNoStringLiteral,
                        format!("`{name}` of an `Enum` is a `String` literal"),
                    ));
                }
                if casts_a_literal_to_the_enum(id, name)
                    && let Some(written) = written
                    && let Some(refused) = forbids_no_category(categories, written)
                {
                    return Some(refused);
                }
            }
            // A string literal that the call follows, beside an `Enum` it is given: an operand of
            // a comparison, or the value `fill_null` fills.
            if let Some(written) = literal
                && let Some(Dtype::Enum(categories)) = self.categories_at(operand.categories)
            {
                if fills_with_a_string(id, name, false) {
                    return Some((
                        Rule::EnumFillTakesNoStringLiteral,
                        format!("`{id}` of an `Enum` follows a `String` literal"),
                    ));
                }
                if matches!(
                    id,
                    "Expr.lt" | "Expr.le" | "Expr.gt" | "Expr.ge" | "Expr.is_between"
                ) && let Some(written) = written
                    && let Some(refused) = forbids_no_category(categories, written)
                {
                    return Some(refused);
                }
            }
        }
        None
    }
}
