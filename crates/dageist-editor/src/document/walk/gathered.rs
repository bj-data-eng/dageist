//! What a list or an array that a call gathers is of, at every depth: the unit, the zone and the
//! precision of the elements of the lists and the arrays that are gathered, which the class of a
//! dtype does not say.

use super::time::Supertype;
use super::{FieldsAt, FullAt, Operand, Walker, Zone};
use dageist_catalog::allowed::{Inner, Representative, ResultDtype, unknown_dtype};
use dageist_engine_contract::{Dtype, TimeUnit};

/// The parts of a dtype that the walk follows beside its class.
#[derive(Clone, Copy)]
pub(super) struct Parts {
    pub(super) unit: Option<TimeUnit>,
    pub(super) zone: Option<Zone>,
    pub(super) decimal: Option<(usize, usize)>,
    pub(super) width: Option<usize>,
    pub(super) fields: Option<FieldsAt>,
    pub(super) categories: Option<super::CategoriesAt>,
}

/// How coarse a unit is: the coarser a unit, the fewer of its ticks make a second.
const fn coarseness(unit: TimeUnit) -> u8 {
    match unit {
        TimeUnit::Milliseconds => 0,
        TimeUnit::Microseconds => 1,
        TimeUnit::Nanoseconds => 2,
    }
}

fn coarser(first: TimeUnit, second: TimeUnit) -> TimeUnit {
    if coarseness(first) <= coarseness(second) {
        first
    } else {
        second
    }
}

/// Whether a dtype has a unit, a zone or a precision at some depth, which the class of it does not
/// say.
pub(super) fn has_a_part(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Datetime(..) | Dtype::Duration(_) | Dtype::Decimal(..) => true,
        Dtype::List(element) | Dtype::Array(element, _) => has_a_part(element),
        _ => false,
    }
}

/// Whether two elements differ in the unit of a `Datetime`, at the depth it stands: the elements of
/// two arrays of `Datetime` values, and the `Datetime` values in the lists that two arrays hold,
/// which the class of a dtype leaves open. The other parts that a dtype has, the `Duration` values,
/// the decimals, the zones and the arrays in arrays, are in arrays and lists that the tables do not
/// measure or give no class, which the rule `element-dtype-is-measured` refuses or the walk says it
/// cannot tell before this is asked.
fn differ_in_a_unit(first: &Dtype, second: &Dtype) -> bool {
    match (first, second) {
        (Dtype::Datetime(one, _), Dtype::Datetime(other, _)) => one != other,
        (Dtype::List(one), Dtype::List(other)) => differ_in_a_unit(one, other),
        _ => false,
    }
}

/// The supertype Polars finds for two elements, where they are of one dtype but for a unit: the
/// coarser unit of two `Datetime` values or two `Duration` values, at every depth of the lists and
/// the arrays of them.
fn supertype(first: &Dtype, second: &Dtype) -> Option<Dtype> {
    match (first, second) {
        (Dtype::Datetime(one, first_zone), Dtype::Datetime(other, second_zone))
            if first_zone == second_zone =>
        {
            Some(Dtype::Datetime(coarser(*one, *other), first_zone.clone()))
        }
        (Dtype::Duration(one), Dtype::Duration(other)) => {
            Some(Dtype::Duration(coarser(*one, *other)))
        }
        // The supertype of a date and a naive `Datetime` is that `Datetime`, in its own unit.
        (Dtype::Date, Dtype::Datetime(unit, None)) | (Dtype::Datetime(unit, None), Dtype::Date) => {
            Some(Dtype::Datetime(*unit, None))
        }
        // Arrays of two widths are no one dtype: the width of the first stands here, and the walk
        // says that what the call gives is not known.
        (Dtype::Array(one, width), Dtype::Array(other, _)) => {
            Some(Dtype::Array(Box::new(supertype(one, other)?), *width))
        }
        _ => None,
    }
}

/// The supertype Polars finds for two values that `list` collects, each as one element of a list:
/// one dtype is itself, a null takes the dtype of the other, two lists give a list of the supertype
/// of their elements, and so do a list and an array and two arrays of two widths, and two arrays of
/// one width give an array of that width.
fn collected_supertype(first: &Dtype, second: &Dtype) -> Option<Dtype> {
    let list = |one: &Dtype, other: &Dtype| {
        collected_supertype(one, other).map(|element| Dtype::List(Box::new(element)))
    };
    match (first, second) {
        (one, other) if one == other => Some(one.clone()),
        (Dtype::Null, other) | (other, Dtype::Null) => Some(other.clone()),
        (Dtype::Array(one, width), Dtype::Array(other, another)) if width == another => Some(
            Dtype::Array(Box::new(collected_supertype(one, other)?), *width),
        ),
        (Dtype::List(one) | Dtype::Array(one, _), Dtype::List(other) | Dtype::Array(other, _)) => {
            list(one, other)
        }
        _ => supertype(first, second),
    }
}

/// What a value is when it is gathered into an array: the element of an array, which `concat_arr`
/// extends, and any other value as it is.
fn element_of_an_array(dtype: &Dtype) -> &Dtype {
    match dtype {
        Dtype::Array(element, _) => element,
        other => other,
    }
}

/// What a value is when it is gathered into a list: the element of a list, which `concat_list`
/// extends, and any other value, an array included, as it is.
fn element_of_a_list(dtype: &Dtype) -> &Dtype {
    match dtype {
        Dtype::List(element) => element,
        other => other,
    }
}

/// The dtype inside every `List` and `Array` of `dtype`, which is `dtype` itself where it is none.
fn leaf_of(dtype: &Dtype) -> &Dtype {
    match dtype {
        Dtype::List(inner) | Dtype::Array(inner, _) => leaf_of(inner),
        other => other,
    }
}

impl Walker<'_> {
    /// Holds a dtype in full, once.
    pub(super) fn hold_full(&mut self, dtype: Dtype) -> FullAt {
        let at = self
            .fulls
            .iter()
            .position(|held| *held == dtype)
            .unwrap_or_else(|| {
                self.fulls.push(dtype);
                self.fulls.len() - 1
            });
        FullAt(at)
    }

    /// The dtype `operand` is, as the walk follows it, where it follows every part of it: the dtype
    /// in full where the operand holds it, and otherwise the class of it with the time unit, the
    /// time zone, the width, the precision and the scale, or the fields, that it holds. `None`
    /// where the class has a part that the walk does not follow, as a `Datetime` of no known
    /// time unit does, or an `Array` or a `List` of a dtype that has a part.
    pub(super) fn dtype_given(&self, operand: &Operand) -> Option<Dtype> {
        if let Some(at) = operand.full {
            return Some(self.fulls[at.0].clone());
        }
        self.dtype_of_parts(
            operand.dtype?,
            Parts {
                unit: operand.unit,
                zone: operand.zone,
                decimal: operand.decimal,
                width: operand.width,
                fields: operand.fields,
                categories: operand.categories,
            },
        )
    }

    /// The dtype of the class `class` in full, with the parts the walk follows of it, where it
    /// follows every one.
    pub(super) fn dtype_of_parts(&self, class: Representative, parts: Parts) -> Option<Dtype> {
        match class {
            Representative::Datetime => Some(Dtype::Datetime(parts.unit?, None)),
            Representative::DatetimeZoned => match parts.zone {
                Some(Zone::Named(at)) => {
                    Some(Dtype::Datetime(parts.unit?, Some(self.zones[at].clone())))
                }
                _ => None,
            },
            Representative::Duration => Some(Dtype::Duration(parts.unit?)),
            Representative::Decimal => parts
                .decimal
                .map(|(precision, scale)| Dtype::Decimal(precision, scale)),
            Representative::Struct => {
                // A struct whose fields the walk reads as none may be one whose fields Polars reads
                // from the rows, as `list.to_struct` without names makes.
                let fields = &self.fieldsets[parts.fields?.0];
                (!fields.is_empty()
                    && fields
                        .clone()
                        .into_iter()
                        .all(|field| field.dtype().is_some()))
                .then(|| fields.dtype())
            }
            class if class.holds_categories() => {
                let categories = self.categories_at(parts.categories)?;
                match class {
                    Representative::Array(_) => {
                        Some(Dtype::Array(Box::new(categories.clone()), parts.width?))
                    }
                    Representative::List(_) => Some(Dtype::List(Box::new(categories.clone()))),
                    _ => Some(categories.clone()),
                }
            }
            Representative::Array(inner) if !class.holds_a_part_the_class_does_not_say() => Some(
                Dtype::Array(Box::new(inner.class().example_dtype()), parts.width?),
            ),
            Representative::Array(_) => None,
            class if class.holds_a_part_the_class_does_not_say() => None,
            class => Some(class.example_dtype()),
        }
    }

    /// The dtypes in full of `arguments`, where every one of them is known.
    fn fulls_of(&self, arguments: &[(String, Operand)]) -> Option<Vec<&Dtype>> {
        arguments
            .iter()
            .map(|(_, operand)| operand.full.map(|at| &self.fulls[at.0]))
            .collect()
    }

    /// Whether two of the values an array gathers are `Datetime` values of two units, once the
    /// arrays among them are read as what they hold, which Polars refuses as it refuses two dtypes
    /// that differ.
    pub(super) fn gathers_other_parts(&self, arguments: &[(String, Operand)]) -> bool {
        let known: Vec<&Dtype> = arguments
            .iter()
            .filter_map(|(_, operand)| operand.full.map(|at| &self.fulls[at.0]))
            .map(element_of_an_array)
            .collect();
        known.iter().enumerate().any(|(at, first)| {
            known[at + 1..]
                .iter()
                .any(|second| differ_in_a_unit(first, second))
        })
    }

    /// The list `list` collects the values of `arguments` into, where the dtype of every one is
    /// known and the walk finds their supertype: a list of it, which no list among them is
    /// extended into.
    pub(super) fn listed_dtype(&self, arguments: &[(String, Operand)]) -> Option<Dtype> {
        let mut given = arguments
            .iter()
            .map(|(_, operand)| self.dtype_given(operand));
        let first = given.next()??;
        let element = given.try_fold(first, |held, next| collected_supertype(&held, &next?))?;
        Some(Dtype::List(Box::new(element)))
    }

    /// What `repeat_by` gives after a value of the class `class`, whose dtype in full is
    /// `received` where the walk knows every part of it: a list of it. Where the walk does not,
    /// the class alone says the list of a scalar, and a list of a dtype the walk does not know is
    /// a list of a list, an array or a struct.
    pub(super) fn repeated_result(class: Representative, received: Option<Dtype>) -> ResultDtype {
        match received {
            Some(received) => ResultDtype::of_dtype(Dtype::List(Box::new(received))),
            None => match Inner::of_class(class) {
                Some(inner) => ResultDtype::of_class_alone(Representative::List(inner)),
                None => ResultDtype::of_dtype(Dtype::List(Box::new(unknown_dtype()))),
            },
        }
    }

    /// What `reshape` gives a value of the class `class` in the shape `dimensions`, which the rule
    /// of the dimensions allows: the dtype inside every `List` and `Array` of it, in one `Array`
    /// for each dimension after the first, whose widths they are. `received` is the dtype of
    /// the value in full, where the walk holds it, and `parts` are what it follows of the value
    /// otherwise. Where the walk does not know a part of the inner dtype, it gives the class
    /// alone where a class says it, and otherwise arrays of a dtype it does not know.
    pub(super) fn reshaped_result(
        &self,
        class: Representative,
        received: Option<&Dtype>,
        parts: Parts,
        dimensions: &[i64],
    ) -> ResultDtype {
        let after = dimensions.get(1..).unwrap_or_default();
        let wrapped = |inner: Dtype| {
            after.iter().rev().fold(inner, |held, width| {
                let width = usize::try_from(*width).unwrap_or_default();
                Dtype::Array(Box::new(held), width)
            })
        };
        let leaf_class = class.element().map_or(class, Inner::class);
        let leaf = received.map(|dtype| leaf_of(dtype).clone()).or_else(|| {
            // What the walk follows of a list or an array is of its inner dtype, and a width
            // is of an array.
            let fields = parts.fields.filter(|_| class == Representative::Struct);
            self.dtype_of_parts(
                leaf_class,
                Parts {
                    width: None,
                    fields,
                    ..parts
                },
            )
        });
        match (leaf, after) {
            (Some(leaf), _) => ResultDtype::of_dtype(wrapped(leaf)),
            (None, []) if leaf_class == Representative::Struct => {
                ResultDtype::struct_of_unknown_fields()
            }
            (None, []) => ResultDtype::of_class_alone(leaf_class),
            (None, [_]) => match Inner::of_class(leaf_class) {
                Some(inner) => ResultDtype::of_class_alone(Representative::Array(inner)),
                None => ResultDtype::of_dtype(wrapped(unknown_dtype())),
            },
            (None, _) => ResultDtype::of_dtype(wrapped(unknown_dtype())),
        }
    }

    /// The dtype in full of what `list` gives of `arguments`, where the tables say `result`: the
    /// list it collects them into where the walk finds their supertype; otherwise what the unit,
    /// the zone and the precision of the values make of a list of scalars, and a list of a dtype
    /// the walk does not know where the tables say a list of lists, arrays or structs, of which
    /// they measured one. `None` where the tables' dtype stands.
    pub(super) fn collected_list(
        &self,
        arguments: &[(String, Operand)],
        result: Option<&ResultDtype>,
    ) -> Option<ResultDtype> {
        if let Some(dtype) = self.listed_dtype(arguments) {
            return Some(ResultDtype::of_dtype(dtype));
        }
        match result?.class() {
            Some(_) => Supertype::of("polars.list", result, arguments)?.dtype(
                "polars.list",
                arguments,
                &self.zones,
            ),
            None => Some(ResultDtype::of_dtype(Dtype::List(
                Box::new(unknown_dtype()),
            ))),
        }
    }

    /// What a call that gathers the values of `arguments` into a list or an array gives, where the
    /// dtype of every one is known in full: a list of their supertype, and an array as wide
    /// as all of them together of the dtype they all are.
    pub(super) fn gathered_dtype(
        &self,
        function: &str,
        arguments: &[(String, Operand)],
    ) -> Option<ResultDtype> {
        let fulls = self.fulls_of(arguments)?;
        match function {
            "polars.concat_list" => {
                let mut elements = fulls.iter().map(|dtype| element_of_a_list(dtype));
                let first = elements.next()?.clone();
                let element = elements.try_fold(first, |held, next| supertype(&held, next))?;
                Some(ResultDtype::of_dtype(Dtype::List(Box::new(element))))
            }
            "polars.concat_arr" => {
                let mut elements = fulls.iter().map(|dtype| element_of_an_array(dtype));
                let first = elements.next()?;
                let width = fulls
                    .iter()
                    .map(|dtype| match dtype {
                        Dtype::Array(_, width) => *width,
                        _ => 1,
                    })
                    .sum();
                Some(ResultDtype::of_dtype(Dtype::Array(
                    Box::new(first.clone()),
                    width,
                )))
            }
            _ => None,
        }
    }
}
