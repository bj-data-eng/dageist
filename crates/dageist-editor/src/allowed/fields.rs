//! What a `Struct` holds, and what the calls that read, name and make structs say of it.
//!
//! The tables hold one class for every struct, [`Representative::Struct`], and one for a `List`
//! and one for an `Array` of `Struct`, each measured on a struct of two fields, so what depends on
//! the fields is not the tables': it is worked out here from the fields the walk carries, the way
//! an `Array`'s width and a `Datetime`'s time zone are carried beside the class. The fields that
//! a `List` or an `Array` of `Struct` holds are those of its inner `Struct`. A struct's fields are
//! the names in order and the dtype of each, as far as they are known; a field whose dtype no
//! class of the tables covers has no class. Where the walk lost the fields it carries none, and
//! says so, as it does for any dtype it does not know. It never gives the fields that the tables
//! measured for the fields of a value, nor, for a field that a call makes, the dtype the tables
//! measured a class on where the class stands for more than one. A field that a call makes takes
//! a time unit, a time zone and a precision only from a dtype that the walk follows exactly, as
//! `walk/exact.rs` says, and the categories and the width that the walk knows.

use dageist_catalog::Entry;
use dageist_catalog::allowed::{
    Inner, Representative, ResultDtype, any_holds_binary, class_of_unknown_dtype, dtype_name,
    gives_another_dtype_beside_a_null, holds_binary, inner_struct, is_a_number,
    operator_beside_a_null, rule_refusal, rule_refusal_because, unknown_dtype,
    unknown_dtype_of_class,
};
use dageist_engine_contract::polars::{QueryError, QuestionContext};
use dageist_engine_contract::{Categories, Dtype, EngineError, Refusal, Rule};

use super::offers::chosen::Chosen;

/// How many fields a struct the walk makes holds at most: a call that makes more, as `splitn`
/// does of an `n` far beyond any string's length, gives a struct whose fields are not carried.
const MOST_FIELDS: usize = 4096;

/// One field of a struct: its name, and its dtype as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    name: String,
    /// The dtype in full, `None` where it is not known. A field that is a struct holds the dtype
    /// made of its fields, in which a dtype that is not known stands as the one the tables write
    /// `?`.
    dtype: Option<Dtype>,
    /// The class of a field whose dtype is not known in full, where the walk knows the class:
    /// a time unit, a time zone, a precision or a width is not followed. What the class alone
    /// decides is judged of it.
    class_alone: Option<Representative>,
    /// What a field that is a struct holds, where that is known.
    fields: Option<Fields>,
    /// Whether the field was made of a numeric literal without an explicit dtype, whose dtype
    /// Polars keeps dynamic. What reads the field and is combined with another numeric value gives
    /// the dtype of that value, not the one the struct is written with.
    from_literal_without_dtype: bool,
    /// The width of the `Array` the field is, where it is one whose width is known.
    width: Option<usize>,
}

impl Field {
    /// The dtype of the field as a result, `None` where it is not known.
    pub(crate) fn result_dtype(&self) -> Option<ResultDtype> {
        let result = match &self.dtype {
            Some(dtype) => ResultDtype::of_dtype(dtype.clone()),
            None => ResultDtype::of_class_alone(self.class_alone?),
        };
        // A dynamic literal takes the dtype of the numeric value it is combined with,
        // which the tables do not say.
        Some(if self.from_literal_without_dtype {
            result.without_class()
        } else {
            result
        })
    }

    /// The field `name` of the runtime dtype `dtype`.
    #[must_use]
    pub fn of_dtype(name: impl Into<String>, dtype: &Dtype) -> Self {
        let class_alone = class_of_unknown_dtype(dtype);
        Self {
            name: name.into(),
            dtype: Some(dtype.clone())
                .filter(|dtype| class_alone.is_none() && *dtype != unknown_dtype()),
            class_alone,
            fields: Fields::of_dtype(dtype),
            from_literal_without_dtype: false,
            width: match dtype {
                Dtype::Array(_, width) => Some(*width),
                _ => None,
            },
        }
    }

    /// The field `name` of a class the walk knows, or of no dtype where it does not: of the dtype
    /// the tables measured the class on, and of no dtype where the class holds categories or a
    /// `Struct`, whose categories and fields the tables' are not.
    #[must_use]
    pub fn of_class(name: impl Into<String>, class: Option<Representative>) -> Self {
        Self {
            name: name.into(),
            dtype: class
                .filter(|class| !class.holds_categories() && !class.holds_a_struct())
                .map(Representative::example_dtype),
            class_alone: None,
            fields: None,
            from_literal_without_dtype: false,
            width: None,
        }
    }

    /// The field `name` of a value of the class `class`, which holds a `Struct` of the fields
    /// `fields`, an `Array` of the width `width`: of no dtype where the fields, or the width of an
    /// `Array`, are not known.
    fn of_structs(
        name: &str,
        class: Representative,
        fields: Option<&Fields>,
        width: Option<usize>,
    ) -> Self {
        Self {
            name: name.to_owned(),
            dtype: fields.and_then(|fields| class.dtype_of_fields(fields.dtype(), width)),
            class_alone: None,
            fields: fields.filter(|_| class == Representative::Struct).cloned(),
            from_literal_without_dtype: false,
            width: width.filter(|_| matches!(class, Representative::Array(_))),
        }
    }

    /// The field `name` of a value of the class `class` whose dtype in full the walk does not
    /// follow, an `Array` of the width `width` where it knows one. Where the class stands for more
    /// than one dtype, by a time unit, a time zone, a precision or a width, the field has the
    /// class and no dtype, so that the dtype the tables measured the class on is never given for
    /// a value. Categories and fields are not the tables', so a class that holds them is none.
    fn of_followed(name: &str, class: Option<Representative>, width: Option<usize>) -> Self {
        let class = class.filter(|class| !class.holds_categories() && !class.holds_a_struct());
        match class {
            Some(class) if class.holds_a_part_the_class_does_not_say() => {
                Self::of_class_alone(name, class)
            }
            Some(array @ Representative::Array(_)) => width.map_or_else(
                || Self::of_class_alone(name, array),
                |width| Self::of_class(name, class).at_width(width),
            ),
            _ => Self::of_class(name, class),
        }
    }

    /// The field `name` of the class `class` and of no dtype.
    fn of_class_alone(name: &str, class: Representative) -> Self {
        Self {
            class_alone: Some(class),
            ..Self::of_class(name, None)
        }
    }

    /// The field as the struct stores it: the physical dtype Polars keeps its values as, inside a
    /// `List`, an `Array` and a `Struct` too, and `None` where the walk does not say it.
    fn physical(&self) -> Self {
        // The physical dtype of a class alone is the same for every dtype the class stands for,
        // but for the width of an `Array`.
        if let Some(class) = self.class_alone {
            let stored =
                physical_dtype(&class.example_dtype()).and_then(|dtype| Representative::of(&dtype));
            let mut field = Self::of_followed(&self.name, stored, self.width);
            field.from_literal_without_dtype = self.from_literal_without_dtype;
            return field;
        }
        let dtype = self.dtype.as_ref().and_then(physical_dtype);
        Self {
            class_alone: None,
            name: self.name.clone(),
            fields: dtype.as_ref().and_then(Fields::of_dtype),
            width: match &dtype {
                Some(Dtype::Array(_, width)) => Some(*width),
                _ => None,
            },
            dtype,
            from_literal_without_dtype: self.from_literal_without_dtype,
        }
    }

    /// Whether the field was made of a numeric literal without an explicit dtype, which stays open.
    pub(crate) const fn is_from_literal_without_dtype(&self) -> bool {
        self.from_literal_without_dtype
    }

    /// The width of the `Array` the field is, where it is known.
    #[must_use]
    pub const fn width(&self) -> Option<usize> {
        self.width
    }

    /// The field's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The class of the field, `None` where it is not known or the tables cover none.
    #[must_use]
    pub fn class(&self) -> Option<Representative> {
        self.dtype
            .as_ref()
            .and_then(Representative::of)
            .or(self.class_alone)
    }

    /// The field's dtype, `None` where it is not known.
    #[must_use]
    pub const fn dtype(&self) -> Option<&Dtype> {
        self.dtype.as_ref()
    }

    /// The dtype as it is shown: as the tables write it; the class where the dtype is not known in
    /// full, as a refusal writes a class; and `?` where the class is not known either.
    #[must_use]
    pub fn shown(&self) -> String {
        match (&self.dtype, self.class_alone) {
            (Some(dtype), _) => dtype_name(dtype),
            (None, Some(class)) => class.class_name(),
            (None, None) => dtype_name(&unknown_dtype()),
        }
    }

    /// The same field, which is an `Array` of the width `width` where it is one the tables
    /// measured.
    fn at_width(mut self, width: usize) -> Self {
        self.width = Some(width);
        self.dtype = self
            .dtype
            .take()
            .map(|dtype| ResultDtype::of_dtype(dtype).of_width(width))
            .and_then(ResultDtype::into_dtype);
        self
    }

    /// What the field holds where it is a struct and that is known.
    #[must_use]
    pub const fn fields(&self) -> Option<&Fields> {
        self.fields.as_ref()
    }

    /// The same field under another name.
    fn named(&self, name: &str) -> Self {
        Self {
            name: name.to_owned(),
            ..self.clone()
        }
    }
}

/// The physical dtype Polars stores the values of `dtype` as: an `Int32` for a `Date`, an `Int64`
/// for a `Datetime`, a `Duration` and a `Time`, an `Int128` for a `Decimal`, the unsigned integer
/// of the codes for a `Categorical` and an `Enum`, and the same inside a `List`, an `Array` and a
/// `Struct`; every other dtype is stored as it is.
pub(crate) fn physical_dtype(dtype: &Dtype) -> Option<Dtype> {
    Some(match dtype {
        Dtype::Date => Dtype::Int32,
        Dtype::Datetime(..) | Dtype::Duration(_) | Dtype::Time => Dtype::Int64,
        Dtype::Decimal(..) => Dtype::Int128,
        Dtype::Categorical(categories) => categories.physical().dtype(),
        Dtype::Enum(categories) => categories.physical().dtype(),
        Dtype::List(inner) => Dtype::List(Box::new(physical_dtype(inner)?)),
        Dtype::Array(inner, width) => Dtype::Array(Box::new(physical_dtype(inner)?), *width),
        Dtype::Struct(fields) => Dtype::Struct(
            fields
                .iter()
                .map(|field| {
                    physical_dtype(field.dtype())
                        .map(|stored| dageist_engine_contract::Field::new(field.name(), stored))
                })
                .collect::<Option<Vec<_>>>()?,
        ),
        Dtype::Unclassified { .. } => return None,
        other => other.clone(),
    })
}

/// A name that two fields of a struct would have, which Polars refuses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFieldName(String);

impl DuplicateFieldName {
    /// The name two fields would have.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for DuplicateFieldName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "two `Struct` fields would be named {:?}; give each field its own name",
            self.0
        )
    }
}

impl std::error::Error for DuplicateFieldName {}

/// The fields of a struct, in order. No two of them have one name, which Polars refuses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fields(Vec<Field>);

impl Fields {
    /// Whether `other` are these fields, as far as the walk shows it: they compare as equal, and
    /// it knows of each field its dtype in full, its class, or what it holds. Fields of which it
    /// knows none of these are not shown to be the same.
    pub(crate) fn are_shown_as(&self, other: &Self) -> bool {
        self == other && self.is_told()
    }

    /// Whether the walk knows of each field its dtype in full, its class, or what it holds.
    fn is_told(&self) -> bool {
        self.0.iter().all(|field| match &field.fields {
            Some(fields) => fields.is_told(),
            None => {
                field.class_alone.is_some()
                    || field
                        .dtype
                        .as_ref()
                        .is_some_and(|dtype| !dtype_name(dtype).contains('?'))
            }
        })
    }

    /// The fields of `dtype`, if it is a struct.
    #[must_use]
    pub fn of_dtype(dtype: &Dtype) -> Option<Self> {
        let Dtype::Struct(fields) = dtype else {
            return None;
        };
        let fields = fields
            .iter()
            .map(|field| Field::of_dtype(field.name(), field.dtype()))
            .collect();
        Self::new(fields).ok()
    }

    /// The fields of the `Struct` that a value of `dtype` is, or holds inside its `List` and
    /// `Array`.
    #[must_use]
    pub fn held_by(dtype: &Dtype) -> Option<Self> {
        Self::of_dtype(inner_struct(dtype).unwrap_or(dtype))
    }

    /// Each field as the struct stores it: its physical dtype.
    #[must_use]
    pub(crate) fn physical(&self) -> Option<Self> {
        Self::new(self.iter().map(Field::physical).collect()).ok()
    }

    /// The fields `fields`, in order.
    ///
    /// # Errors
    ///
    /// The first name that two of them share, which Polars refuses.
    pub fn new(fields: Vec<Field>) -> Result<Self, DuplicateFieldName> {
        for (at, field) in fields.iter().enumerate() {
            if fields[..at].iter().any(|before| before.name == field.name) {
                return Err(DuplicateFieldName(field.name.clone()));
            }
        }
        Ok(Self(fields))
    }

    /// The fields, in order.
    pub fn iter(&self) -> std::slice::Iter<'_, Field> {
        self.0.iter()
    }

    /// How many fields there are.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there is no field.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The field called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Field> {
        self.0.iter().find(|field| field.name == name)
    }

    /// Whether a field was made of a numeric literal without an explicit dtype, which stays open.
    pub(crate) fn has_a_literal_without_dtype_field(&self) -> bool {
        self.0.iter().any(|field| {
            field.is_from_literal_without_dtype()
                || field
                    .fields
                    .as_ref()
                    .is_some_and(Fields::has_a_literal_without_dtype_field)
        })
    }

    /// Whether a field holds `Binary` at any depth, and `None` where the walk does not say: a
    /// field whose dtype it does not know, a `Struct` whose fields it does not know, a `Map` or an
    /// extension dtype. A field that is `Binary` answers for the whole.
    #[must_use]
    pub fn holds_binary(&self) -> Option<bool> {
        any_holds_binary(self.0.iter().map(|field| {
            match (&field.fields, &field.dtype) {
                (Some(fields), _) => fields.holds_binary(),
                // The dtype of the class of a `Struct` is that of no field of this one.
                (None, Some(Dtype::Struct(_))) => None,
                // A class alone holds `Binary` where it is `Binary` or an `Array` of it.
                (None, None) => field
                    .class_alone
                    .map(|class| class == Representative::Array(Inner::Binary)),
                (None, Some(dtype)) => holds_binary(dtype),
            }
        }))
    }

    /// The names of the fields, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(Field::name)
    }

    /// The dtype of the struct, in which a field whose dtype is not known holds the one the tables
    /// write `?`.
    #[must_use]
    pub fn dtype(&self) -> Dtype {
        Dtype::Struct(
            self.0
                .iter()
                .map(|field| {
                    dageist_engine_contract::Field::new(
                        field.name.as_str(),
                        field.dtype.clone().unwrap_or_else(|| {
                            field
                                .class_alone
                                .map_or_else(unknown_dtype, unknown_dtype_of_class)
                        }),
                    )
                })
                .collect(),
        )
    }

    /// The struct as the tables write the dtype of it: `Struct(x: Int64, y: String)`.
    #[must_use]
    pub fn written(&self) -> String {
        dtype_name(&self.dtype())
    }
}

impl<'a> IntoIterator for &'a Fields {
    type Item = &'a Field;
    type IntoIter = std::slice::Iter<'a, Field>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// One input of a call that makes a struct of what it is given, as `polars.struct` does: the name
/// it writes, where that is known, and the dtype it has, where that is.
#[derive(Debug, Clone, Copy)]
pub struct StructArgument<'a> {
    name: Option<&'a str>,
    class: Option<Representative>,
    fields: Option<&'a Fields>,
    literal_without_dtype: bool,
    width: Option<usize>,
    dtype: Option<&'a Dtype>,
}

impl<'a> StructArgument<'a> {
    /// An input that writes the name `name`, if it is known, and is of the class `class`, with the
    /// fields `fields` where it is a struct whose fields are known.
    #[must_use]
    pub const fn new(
        name: Option<&'a str>,
        class: Option<Representative>,
        fields: Option<&'a Fields>,
    ) -> Self {
        Self {
            name,
            class,
            fields,
            literal_without_dtype: false,
            width: None,
            dtype: None,
        }
    }

    /// The same input, which is of the dtype `dtype` where the walk carries it in full, which an
    /// input of no class is written with.
    #[must_use]
    pub const fn with_dtype(mut self, dtype: Option<&'a Dtype>) -> Self {
        self.dtype = dtype;
        self
    }

    /// The same input, which is an `Array` of the width `width` where that is known.
    #[must_use]
    pub const fn with_width(mut self, width: Option<usize>) -> Self {
        self.width = width;
        self
    }

    /// Whether the input is a numeric literal without an explicit dtype, or a struct that holds
    /// one.
    pub(super) fn holds_a_literal_without_dtype(&self) -> bool {
        self.literal_without_dtype
            || self
                .fields
                .is_some_and(Fields::has_a_literal_without_dtype_field)
    }

    /// The same input, which is a numeric literal without an explicit dtype where
    /// `literal_without_dtype`.
    #[must_use]
    pub const fn literal_without_dtype_if(mut self, literal_without_dtype: bool) -> Self {
        self.literal_without_dtype = literal_without_dtype;
        self
    }
}

/// What a call gives of a struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Gives {
    /// The call decides no field: it gives what the tables say, and keeps the fields of the
    /// struct it follows where it gives one.
    FromTables,
    /// A struct, whose fields are known or not.
    Struct(Option<Fields>),
    /// The one field of a struct that was read, or `None` where the walk does not know it.
    Field(Option<Field>),
    /// One column for each field, which an unnest writes.
    Columns(Option<Fields>),
    /// A struct the call gives, whose dtype the call does not yet say: the pattern that names the
    /// fields of `extract_groups` is not given.
    Unknown,
    /// A call that reads, drops or renames fields of a struct whose fields the expression does not
    /// know:
    /// whether Polars refuses the names it is given depends on them, so the walk cannot say, and
    /// neither can it say what the call gives.
    Undecided,
}

/// The refusal of a call: the rule and what it says of the case.
pub(super) type Said = (Rule, String);

/// The names an option names, as the walk gives them: the strings the call is given for the
/// parameter.
fn given<'a>(chosen: &Chosen<'a>, parameter: &str) -> Vec<&'a str> {
    chosen
        .names
        .iter()
        .filter(|(name, _)| *name == parameter)
        .map(|(_, text)| *text)
        .collect()
}

/// The word a Boolean option is set to, if it is set.
fn word<'a>(chosen: &Chosen<'a>, parameter: &str) -> Option<&'a str> {
    chosen
        .options
        .iter()
        .find(|(name, _)| *name == parameter)
        .map(|(_, word)| *word)
}

/// The integer a call is given for `parameter`.
fn integer(chosen: &Chosen<'_>, parameter: &str) -> Option<i64> {
    chosen
        .integers
        .iter()
        .find(|(name, _)| *name == parameter)
        .map(|(_, integer)| *integer)
}

/// The column at `index` of a table of `width` columns, or the field at `index` of a `Struct`
/// of `width` fields, counted from the end where it is negative, as Polars counts it: none where
/// it is out of bounds.
pub(crate) fn column_at(index: i64, width: usize) -> Option<usize> {
    if index >= 0 {
        usize::try_from(index).ok().filter(|index| *index < width)
    } else {
        width.checked_sub(usize::try_from(index.unsigned_abs()).ok()?)
    }
}

/// Fields `field_0` and on, each a `String`, `count` of them.
fn string_fields(count: i64) -> Option<Fields> {
    let count = usize::try_from(count)
        .ok()
        .filter(|count| *count <= MOST_FIELDS)?;
    let fields = (0..count)
        .map(|at| Field::of_class(format!("field_{at}"), Some(Representative::String)))
        .collect();
    Fields::new(fields).ok()
}

/// The field `name` of values of the class `class` that a `List` or an `Array` holds: of the
/// categories the expression knows of the values it follows, where the class holds categories.
fn inner_field(name: &str, class: Option<Representative>, chosen: &Chosen<'_>) -> Field {
    match (class, chosen.categories) {
        (Some(class), Some(categories)) if class.holds_categories() => {
            Field::of_dtype(name, categories)
        }
        // The `Struct` that a `List` or an `Array` holds is of the fields the expression carries.
        (Some(class @ Representative::Struct), _) => {
            Field::of_structs(name, class, chosen.fields, None)
        }
        // The inner dtype of what the method follows, where the walk follows it exactly.
        _ => match chosen.followed {
            Some(Dtype::List(inner) | Dtype::Array(inner, _))
                if Representative::of(inner) == class =>
            {
                Field::of_dtype(name, inner)
            }
            _ => Field::of_followed(name, class, None),
        },
    }
}

/// The dtype of a value of the class `class`, which holds categories, of the categories
/// `categories`: a `List` of them, an `Array` of them of the width `width`, or themselves. `None`
/// for a class that holds none, and for an `Array` of no known width.
pub(crate) fn dtype_of_categories(
    class: Representative,
    categories: &Dtype,
    width: Option<usize>,
) -> Option<Dtype> {
    let held = categories.clone();
    class
        .holds_categories()
        .then(|| match class {
            Representative::List(_) => Some(Dtype::List(Box::new(held))),
            Representative::Array(_) => Some(Dtype::Array(Box::new(held), width?)),
            _ => Some(held),
        })
        .flatten()
}

/// The field `name` of the values of the class `class`, which holds categories, of the categories
/// the expression knows of the value it follows; of no dtype where it knows none, or where the
/// class is an `Array` whose width it does not know.
fn categorical_field(name: &str, class: Representative, chosen: &Chosen<'_>) -> Field {
    let dtype = chosen
        .categories
        .and_then(|categories| dtype_of_categories(class, categories, chosen.width));
    match dtype {
        Some(dtype) => Field::of_dtype(name, &dtype),
        None => Field::of_class(name, Some(class)),
    }
}

/// Fields that a `List` or an `Array` is made, named `names`, each of the class `class`: no two
/// names are alike, which Polars accepts and the rule `to-struct-names-are-distinct` refuses.
fn named_fields(
    names: &[&str],
    class: Option<Representative>,
    chosen: &Chosen<'_>,
) -> Result<Fields, Said> {
    let fields = names
        .iter()
        .map(|name| inner_field(name, class, chosen))
        .collect();
    Fields::new(fields).map_err(|error| {
        (
            Rule::ToStructNamesAreDistinct,
            format!("field name {:?} given twice", error.name()),
        )
    })
}

fn duplicate_field_name(name: &str) -> Said {
    (
        Rule::FieldNamesFitTheStruct,
        format!("field name {name:?} given twice"),
    )
}

/// What the call of `entry` gives of a struct, after a value of the class `receiver`, from what it
/// was chosen to follow and be given, or why a rule refuses it.
///
/// # Errors
///
/// The rule that refuses the call, with what it says of the case.
pub(super) fn gives(
    entry: &Entry,
    receiver: Option<Representative>,
    chosen: &Chosen<'_>,
) -> Result<Gives, Said> {
    let held = chosen.fields;
    let follows_a_struct = receiver == Some(Representative::Struct);
    // The bins of a binning method beside the breakpoints are a struct of three fields.
    if let Some(bins) = chosen.bins
        && bins.with_intervals
    {
        let field = |name: &str, dtype: &Option<Dtype>| {
            dtype.as_ref().map_or_else(
                || Field::of_class(name, None),
                |dtype| Field::of_dtype(name, dtype),
            )
        };
        let fields = vec![
            field("bin", &bins.dtype),
            field("left", &bins.breakpoint),
            field("right", &bins.breakpoint),
        ];
        return Ok(Gives::Struct(Fields::new(fields).ok()));
    }
    match entry.id().as_str() {
        "Expr.struct.__getitem__" if follows_a_struct => {
            let (Some(fields), Some(index)) = (held, integer(chosen, "item")) else {
                return Ok(Gives::Undecided);
            };
            let Some(field) = column_at(index, fields.len()).and_then(|at| fields.iter().nth(at))
            else {
                return Err((
                    Rule::FieldIndexIsInTheStruct,
                    format!(
                        "cannot get the {index}-th column when schema has {} columns",
                        fields.len()
                    ),
                ));
            };
            Ok(Gives::Field(Some(field.clone())))
        }
        "Expr.struct.field" if follows_a_struct => {
            let names: Vec<&str> = given(chosen, "name")
                .into_iter()
                .chain(given(chosen, "more_names"))
                .collect();
            let Some(fields) = held else {
                return Ok(Gives::Undecided);
            };
            let mut read = Vec::new();
            for name in &names {
                let Some(field) = fields.get(name) else {
                    return Err(not_a_field(name));
                };
                read.push(field.clone());
            }
            Ok(match read.as_slice() {
                [only] => Gives::Field(Some(only.clone())),
                _ => Gives::Columns(Fields::new(read).ok()),
            })
        }
        "Expr.fill_null" if follows_a_struct => match word(chosen, "strategy") {
            Some(strategy @ ("min" | "max" | "mean" | "zero" | "one")) => Err((
                Rule::StructIsFilledForwardOrBackward,
                format!("`strategy='{strategy}'`"),
            )),
            _ => Ok(Gives::FromTables),
        },
        "Expr.struct.drop" if follows_a_struct => {
            let names = given(chosen, "names");
            let Some(fields) = held else {
                // Names that are no field are left alone where the drop is not strict.
                return Ok(if word(chosen, "strict") == Some("false") {
                    Gives::Struct(None)
                } else {
                    Gives::Undecided
                });
            };
            if word(chosen, "strict") != Some("false")
                && let Some(name) = names.iter().find(|name| fields.get(name).is_none())
            {
                return Err(not_a_field(name));
            }
            let kept = fields
                .iter()
                .filter(|field| !names.contains(&field.name()))
                .cloned()
                .collect();
            Ok(Gives::Struct(Fields::new(kept).ok()))
        }
        "Expr.struct.rename_fields" if follows_a_struct => {
            let new = given(chosen, "names");
            let Some(fields) = held else {
                return Ok(Gives::Undecided);
            };
            if new.len() != fields.len() {
                return Err((
                    Rule::FieldNamesFitTheStruct,
                    names_given("names", new.len()),
                ));
            }
            let renamed = fields
                .iter()
                .zip(&new)
                .map(|(field, name)| field.named(name))
                .collect();
            Fields::new(renamed)
                .map(|fields| Gives::Struct(Some(fields)))
                .map_err(|error| duplicate_field_name(error.name()))
        }
        "Expr.name.prefix_fields" | "Expr.name.suffix_fields" if follows_a_struct => {
            let Some(fields) = held else {
                return Ok(Gives::Undecided);
            };
            let prefixed = entry.id().as_str() == "Expr.name.prefix_fields";
            let string = given(chosen, if prefixed { "prefix" } else { "suffix" })
                .first()
                .copied()
                .unwrap_or_default();
            let renamed = fields
                .iter()
                .map(|field| {
                    let name = field.name();
                    field.named(&if prefixed {
                        format!("{string}{name}")
                    } else {
                        format!("{name}{string}")
                    })
                })
                .collect();
            Fields::new(renamed)
                .map(|fields| Gives::Struct(Some(fields)))
                .map_err(|error| duplicate_field_name(error.name()))
        }
        "Expr.struct.unnest" if follows_a_struct => Ok(match held {
            // A struct of one field is one column, as the field it holds is read.
            Some(fields) => match fields.0.as_slice() {
                [only] => Gives::Field(Some(only.clone())),
                _ => Gives::Columns(Some(fields.clone())),
            },
            None => Gives::Columns(None),
        }),
        "Expr.struct.eval" if follows_a_struct => made_of(chosen),
        // Each item takes the place of the field of its name, and the others follow the fields.
        "Expr.struct.with_fields" if follows_a_struct => Ok(match made_of(chosen)? {
            Gives::Struct(Some(made)) => Gives::Struct(held.and_then(|held| {
                let mut fields: Vec<Field> = held
                    .iter()
                    .map(|field| made.get(field.name()).unwrap_or(field).clone())
                    .collect();
                fields.extend(
                    made.iter()
                        .filter(|field| held.get(field.name()).is_none())
                        .cloned(),
                );
                Fields::new(fields).ok()
            })),
            other => other,
        }),
        "polars.struct" | "polars.cum_sum_horizontal" => made_of(chosen),
        "Expr.str.split_exact" => {
            let fields =
                integer(chosen, "n").and_then(|parts| string_fields(parts.saturating_add(1)));
            Ok(Gives::Struct(fields))
        }
        "Expr.str.splitn" => Ok(Gives::Struct(integer(chosen, "n").and_then(string_fields))),
        "Expr.list.to_struct" => {
            let names = given(chosen, "fields");
            let element = receiver
                .and_then(Representative::element)
                .map(|inner| inner.class());
            named_fields(&names, element, chosen).map(|fields| Gives::Struct(Some(fields)))
        }
        "Expr.arr.to_struct" => {
            let element = receiver
                .and_then(Representative::element)
                .map(|inner| inner.class());
            let names = given(chosen, "fields");
            if names.is_empty() {
                // Named after their indices, which the width of the `Array` says.
                let Some(width) = chosen.width.filter(|width| *width <= MOST_FIELDS) else {
                    return Ok(Gives::Struct(None));
                };
                let fields = (0..width)
                    .map(|at| inner_field(&format!("field_{at}"), element, chosen))
                    .collect();
                return Ok(Gives::Struct(Fields::new(fields).ok()));
            }
            // Names are counted against the width of the `Array`, which Polars knows and the walk
            // may not: they are no more judged than the fields they would name are known.
            let Some(width) = chosen.width else {
                return Ok(Gives::Undecided);
            };
            if width != names.len() {
                return Err((
                    Rule::FieldNamesFitTheStruct,
                    names_given("fields", names.len()),
                ));
            }
            named_fields(&names, element, chosen).map(|fields| Gives::Struct(Some(fields)))
        }
        "Expr.value_counts" => {
            let Some(name) = chosen.output_name else {
                // A count given a name may be named as the values are, which a pivot's group does
                // not say, and Polars refuses two fields of one name.
                return Ok(if given(chosen, "name").is_empty() {
                    Gives::Struct(None)
                } else {
                    Gives::Undecided
                });
            };
            let counted = given(chosen, "name").first().copied().unwrap_or(
                if word(chosen, "normalize") == Some("true") {
                    "proportion"
                } else {
                    "count"
                },
            );
            // The values keep what the receiver is: a dynamic literal, the fields of a
            // struct, with a dynamic literal in it, and the width of an `Array`.
            let mut values = value_field(name, receiver, chosen);
            values.from_literal_without_dtype = chosen.follows_a_literal_without_dtype;
            let counts = Field::of_class(
                counted,
                Some(if word(chosen, "normalize") == Some("true") {
                    Representative::Float64
                } else {
                    Representative::UInt32
                }),
            );
            Fields::new(vec![values, counts])
                .map(|fields| Gives::Struct(Some(fields)))
                .map_err(|error| duplicate_field_name(error.name()))
        }
        // Python's `hist` gives the counts alone, or a struct of the fields its options ask for
        // beside them.
        "Expr.hist" => {
            let breakpoint = word(chosen, "include_breakpoint") == Some("true");
            let category = word(chosen, "include_category") == Some("true");
            if !breakpoint && !category {
                return Ok(Gives::FromTables);
            }
            let mut fields = Vec::with_capacity(3);
            if breakpoint {
                fields.push(Field::of_class("breakpoint", Some(Representative::Float64)));
            }
            if category {
                fields.push(Field::of_dtype(
                    "category",
                    &Dtype::Categorical(Categories::global()),
                ));
            }
            fields.push(Field::of_class("count", Some(Representative::UInt32)));
            Fields::new(fields)
                .map(|fields| Gives::Struct(Some(fields)))
                .map_err(|error| duplicate_field_name(error.name()))
        }
        // The runs of equal values: how many values in each, a `UInt32`, and the value, of the
        // dtype of what it follows, in that order.
        "Expr.rle" => {
            let mut value = value_field("value", receiver, chosen);
            value.from_literal_without_dtype = chosen.follows_a_literal_without_dtype;
            let length = Field::of_class("len", Some(Representative::UInt32));
            Fields::new(vec![length, value])
                .map(|fields| Gives::Struct(Some(fields)))
                .map_err(|error| duplicate_field_name(error.name()))
        }
        // What a struct stores each field as, which is the field's own physical dtype.
        "Expr.to_physical" if follows_a_struct => {
            Ok(Gives::Struct(held.and_then(|fields| {
                Fields::new(fields.iter().map(Field::physical).collect()).ok()
            })))
        }
        _ => Ok(Gives::FromTables),
    }
}

/// The field `name` that holds the value a call follows, of the dtype it has where the walk knows
/// it in full: a time unit, a time zone, a precision and a width are known only where the
/// expression follows them, so a `Datetime`, a `Duration`, a `Decimal`, a `List` or an `Array` of
/// them, and an `Array` of no known width, are of their class and of no dtype where it does not.
fn value_field(name: &str, receiver: Option<Representative>, chosen: &Chosen<'_>) -> Field {
    // A `Struct` is written with the fields the expression carries, and categories as it knows
    // them, which the arms below do.
    if let Some(class) = receiver
        && !class.holds_a_struct()
        && !class.holds_categories()
        && let Some(dtype) = chosen.followed
        && Representative::of(dtype) == receiver
    {
        return Field::of_dtype(name, dtype);
    }
    let mut value = match receiver {
        Some(class) if class.holds_categories() => categorical_field(name, class, chosen),
        // The fields of a struct are the expression's, and `None` where it lost them.
        Some(class) if class.holds_a_struct() => {
            Field::of_structs(name, class, chosen.fields, chosen.width)
        }
        other => Field::of_followed(name, other, chosen.width),
    };
    if let (Some(width), Some(Representative::Array(_)), Some(_)) =
        (chosen.width, receiver, value.dtype.as_ref())
    {
        value = value.at_width(width);
    }
    value
}

/// The struct that a call makes of the values it is given, each under its name.
fn made_of(chosen: &Chosen<'_>) -> Result<Gives, Said> {
    let made: Option<Vec<Field>> = chosen
        .struct_arguments
        .iter()
        .map(|input| {
            input.name.map(|name| {
                // A value is written with the dtype that the walk follows of it, as a stored
                // field is.
                let mut field = match (input.class, input.dtype) {
                    (Some(class), _) if class.holds_a_struct() && input.fields.is_some() => {
                        Field::of_structs(name, class, input.fields, input.width)
                    }
                    (_, Some(dtype)) => Field::of_dtype(name, dtype),
                    (class, None) => Field::of_followed(name, class, input.width),
                };
                field.from_literal_without_dtype = input.literal_without_dtype;
                if let (Some(width), Some(Representative::Array(_))) = (input.width, input.class) {
                    field = field.at_width(width);
                }
                field
            })
        })
        .collect();
    match made.map(Fields::new) {
        Some(Ok(fields)) => Ok(Gives::Struct(Some(fields))),
        Some(Err(error)) => Err(duplicate_field_name(error.name())),
        // A value whose name the expression does not know, as the columns an unnest writes,
        // may be named as another is, which Polars refuses; two whose names are known and
        // alike are refused whatever it is named.
        None => {
            let mut seen: Vec<&str> = Vec::new();
            for name in chosen
                .struct_arguments
                .iter()
                .filter_map(|input| input.name)
            {
                if seen.contains(&name) {
                    return Err(duplicate_field_name(name));
                }
                seen.push(name);
            }
            Ok(Gives::Undecided)
        }
    }
}

/// The fields of a struct made from a pattern's capture groups.
pub(super) fn pattern_gives(
    chosen: &Chosen<'_>,
    questions: QuestionContext<'_>,
) -> Result<Gives, EngineError> {
    let Some((_, text)) = chosen.patterns.iter().find(|(name, _)| *name == "pattern") else {
        return Ok(Gives::Unknown);
    };
    match questions.engine.pattern_groups(questions.request, text) {
        Ok(names) => {
            let fields = names
                .into_iter()
                .map(|name| Field::of_class(name, Some(Representative::String)))
                .collect();
            Ok(Gives::Struct(Fields::new(fields).ok()))
        }
        // The separate pattern check reports a semantic refusal at its existing location.
        Err(QueryError::Rejected(_)) => Ok(Gives::Struct(None)),
        Err(QueryError::Engine(error)) => Err(error),
    }
}

/// The first argument of a class that `is`, as a clause names it: the parameter it was given for
/// and its dtype, in full where the fields of a struct are known, and its class otherwise.
fn argument_given(chosen: &Chosen<'_>, is: impl Fn(Representative) -> bool) -> Option<String> {
    let (name, class) = chosen.arguments.iter().find(|(_, class)| is(*class))?;
    let in_full = chosen
        .argument_fields
        .iter()
        .find(|(held, fields)| {
            // A struct of no field may be one whose fields Polars reads from the rows.
            held == name && !fields.is_empty() && fields.iter().all(|field| field.dtype().is_some())
        })
        .and_then(|(_, fields)| class.dtype_of_fields(fields.dtype(), None))
        .map(|dtype| dtype_name(&dtype));
    Some(format!(
        "`{name}` `{}`",
        in_full.unwrap_or_else(|| class.class_name())
    ))
}

/// Why Polars always refuses an arithmetic call that follows a struct, or is given one, from what
/// the walk carries: the five calls it does not do on a struct at all, and the operators on a
/// struct that has a field that is not numeric. `None` for the rest, which it does irregularly,
/// field by field.
pub(super) fn arithmetic_refused(
    entry: &Entry,
    receiver: Option<Representative>,
    chosen: &Chosen<'_>,
) -> Option<Refusal> {
    let id = entry.id().as_str();
    let rule = Rule::StructArithmeticNeedsNumbers;
    let struct_receiver = receiver == Some(Representative::Struct);
    let struct_argument = chosen
        .arguments
        .iter()
        .any(|(_, class)| *class == Representative::Struct);
    let symbol = match id {
        // The method and the dtype of the expression are the case, which the case line shows.
        "Expr.abs" | "Expr.neg" | "Expr.sign" | "Expr.clip" | "Expr.pow" if struct_receiver => {
            return Some(rule_refusal(rule));
        }
        // The exponent or the bound is what was given, and it is the `Struct`.
        "Expr.pow" | "Expr.clip" if struct_argument => {
            return argument_given(chosen, |class| class == Representative::Struct)
                .map(|said| rule_refusal_because(rule, &said));
        }
        _ => operator_beside_a_null(id)?,
    };
    // A struct combined with a struct is done field by field, and a sum with a string is one Polars
    // does.
    if struct_receiver && struct_argument {
        return None;
    }
    // A list, a list literal or not, is combined by no operator with a struct, whatever its fields
    // and values.
    if struct_receiver
        && chosen
            .arguments
            .iter()
            .any(|(_, class)| matches!(class, Representative::List(_)))
    {
        return argument_given(chosen, |class| matches!(class, Representative::List(_)))
            .map(|said| rule_refusal_because(rule, &said));
    }
    // Polars refuses one case every time: a numeric or Boolean value combined with it. It combines
    // a string, a null and the rest field by field, which it does irregularly.
    let is_numeric_or_boolean = |class: &Representative| {
        matches!(
            class,
            Representative::Int8
                | Representative::Int16
                | Representative::Int32
                | Representative::Int64
                | Representative::Int128
                | Representative::UInt8
                | Representative::UInt16
                | Representative::UInt32
                | Representative::UInt64
                | Representative::UInt128
                | Representative::Float16
                | Representative::Float32
                | Representative::Float64
                | Representative::Decimal
                | Representative::Boolean
        )
    };
    let has_a_numeric_argument = chosen
        .arguments
        .iter()
        .any(|(_, class)| is_numeric_or_boolean(class))
        || !chosen.literals_without_dtype.is_empty()
        || (!struct_receiver
            && struct_argument
            && receiver.as_ref().is_some_and(is_numeric_or_boolean));
    let sides = chosen
        .fields
        .filter(|_| struct_receiver)
        .into_iter()
        .chain(chosen.argument_fields.iter().map(|(_, fields)| *fields));
    if !has_a_numeric_argument {
        let has_a_null_operand = chosen
            .arguments
            .iter()
            .any(|(_, class)| *class == Representative::Null)
            || (!struct_receiver && receiver == Some(Representative::Null));
        return has_a_null_operand
            .then(|| beside_a_null(id, sides))
            .flatten()
            .map(|field| {
                rule_refusal_because(rule, &format!("`{symbol}` of a null and a struct{field}"))
            });
    }
    sides
        .flat_map(Fields::iter)
        .find(|field| {
            matches!(
                field.class(),
                Some(
                    Representative::String
                        | Representative::Binary
                        | Representative::Date
                        | Representative::Time
                        | Representative::Datetime
                        | Representative::DatetimeZoned
                )
            )
        })
        .map(|field| {
            rule_refusal_because(
                rule,
                &format!(
                    "cannot {symbol} a struct with non-numeric field: (field: {}, dtype: {})",
                    field.name,
                    field.shown()
                ),
            )
        })
}

/// The words of the field for which the operator `id` beside a null gives a value of another
/// dtype than Polars plans, or panics, on a `Struct` of the fields of `sides`, if there is one:
/// what follows "a struct" in the clause. The fields of a `Struct` inside a `Struct` count.
fn beside_a_null<'a>(id: &str, sides: impl Iterator<Item = &'a Fields>) -> Option<String> {
    for fields in sides {
        // `/` gives `Float64` for a `Struct` of numeric fields on no rows.
        if id == "Expr.truediv" {
            let numeric = fields.iter().all(|field| {
                field.dtype().map_or_else(
                    || field.class() == Some(Representative::Decimal),
                    is_a_number,
                )
            });
            if numeric {
                return Some(" of numeric fields".to_owned());
            }
            continue;
        }
        if let Some((path, dtype)) = mistyped_field(id, fields) {
            return Some(format!(": (field: {path}, dtype: {dtype})"));
        }
    }
    None
}

/// The first field of `fields`, or of a `Struct` inside them, whose dtype the operator `id`
/// other than `/` does not keep beside a null, by its path and dtype.
fn mistyped_field(id: &str, fields: &Fields) -> Option<(String, String)> {
    fields.iter().find_map(|field| {
        if let Some(inner) = field.fields() {
            return mistyped_field(id, inner)
                .map(|(path, dtype)| (format!("{}.{path}", field.name), dtype));
        }
        let mistyped = match field.dtype() {
            Some(dtype) => gives_another_dtype_beside_a_null(id, dtype),
            // Of a class alone, the class decides. The precision of a `Decimal` is not known, and
            // is not refused.
            None => match field.class()? {
                Representative::Datetime | Representative::DatetimeZoned => id == "Expr.sub",
                Representative::Array(inner) => matches!(inner, Inner::Boolean | Inner::Null),
                _ => false,
            },
        };
        mistyped.then(|| (field.name.clone(), field.shown()))
    })
}

/// The refusal of a name that is no field of the struct: the name is what was given, and the fields
/// the struct has are in its dtype, which the case line shows.
fn not_a_field(name: &str) -> Said {
    (Rule::FieldIsOfTheStruct, format!("field {name:?}"))
}

/// How many names a parameter was given, as a clause says it.
fn names_given(parameter: &str, count: usize) -> String {
    let names = if count == 1 { "name" } else { "names" };
    format!("`{parameter}` is given {count} {names}")
}

impl Gives {
    /// The dtype a call gives, and the fields of the struct it gives, where it decides them.
    pub(super) fn result(&self) -> Option<(Option<ResultDtype>, Option<Fields>)> {
        Some(match self {
            Self::FromTables => return None,
            Self::Struct(Some(fields)) => (
                Some(ResultDtype::of_dtype(fields.dtype())),
                Some(fields.clone()),
            ),
            Self::Struct(None) => (Some(ResultDtype::struct_of_unknown_fields()), None),
            Self::Field(Some(field)) => (field.result_dtype(), field.fields.clone()),
            Self::Field(None) | Self::Columns(_) | Self::Unknown | Self::Undecided => (None, None),
        })
    }

    /// Whether the call reads a field made of a numeric literal without an explicit dtype.
    pub(super) fn reads_a_literal_without_dtype_field(&self) -> bool {
        matches!(self, Self::Field(Some(field)) if field.is_from_literal_without_dtype())
    }

    /// The width of the `Array` a field read holds, where it is known.
    pub(super) fn width(&self) -> Option<usize> {
        match self {
            Self::Field(Some(field)) => field.width,
            _ => None,
        }
    }

    /// Whether the call reads or renames fields that the expression does not know, so that what
    /// Polars says of it cannot be said.
    pub(super) const fn is_undecided(&self) -> bool {
        matches!(self, Self::Undecided)
    }

    /// The columns an unnest gives, where it gives several and they are known.
    pub(super) const fn columns(&self) -> Option<&Fields> {
        match self {
            Self::Columns(columns) => columns.as_ref(),
            _ => None,
        }
    }
}

/// The result a struct-keeping call gives: the struct the call follows, where its fields are known.
pub(super) fn kept(fields: Option<&Fields>) -> (ResultDtype, Option<Fields>) {
    match fields {
        Some(fields) => (ResultDtype::of_dtype(fields.dtype()), Some(fields.clone())),
        None => (ResultDtype::struct_of_unknown_fields(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_catalog::allowed::Inner;
    use dageist_engine_contract::Field as RuntimeField;

    #[test]
    fn runtime_fields_preserve_order_width_and_unclassified_names() {
        let dtype = Dtype::Struct(vec![
            RuntimeField::new("z", Dtype::Array(Box::new(Dtype::Int64), 7)),
            RuntimeField::new(
                "a",
                Dtype::Struct(vec![RuntimeField::new(
                    "value",
                    Dtype::Unclassified {
                        name: "BinaryOffset".to_owned(),
                        display: "BinaryOffset".to_owned(),
                    },
                )]),
            ),
        ]);
        let fields = Fields::of_dtype(&dtype).expect("a struct of uniquely named fields");

        assert_eq!(fields.names().collect::<Vec<_>>(), ["z", "a"]);
        assert_eq!(fields.get("z").and_then(Field::width), Some(7));
        let nested = fields
            .get("a")
            .and_then(Field::fields)
            .and_then(|fields| fields.get("value"))
            .expect("the nested field");
        assert_eq!(nested.shown(), "BinaryOffset");
        assert_eq!(nested.class(), None);
        assert_eq!(
            fields.written(),
            "Struct(z: Array(Int64, 7), a: Struct(value: BinaryOffset))",
        );
    }

    #[test]
    fn a_field_of_a_class_that_stands_for_more_than_one_dtype_has_none() {
        let of = |class, width| Field::of_followed("f", Some(class), width).dtype().cloned();

        assert_eq!(of(Representative::Decimal, None), None);
        assert_eq!(of(Representative::Datetime, None), None);
        assert_eq!(of(Representative::Int64, None), Some(Dtype::Int64));
        let integers = Representative::Array(Inner::Int64);
        assert_eq!(of(integers, None), None);
        assert_eq!(
            of(integers, Some(3)),
            Some(Dtype::Array(Box::new(Dtype::Int64), 3))
        );
    }

    #[test]
    fn a_field_of_a_class_alone_keeps_it_through_the_dtype_of_its_struct() {
        let made = Fields::new(vec![
            Field::of_followed("d", Some(Representative::Decimal), None),
            Field::of_followed("t", Some(Representative::Datetime), None),
        ])
        .expect("two names");

        let read = Fields::of_dtype(&made.dtype()).expect("a struct");

        assert_eq!(made.written(), "Struct(d: ?, t: ?)");
        for fields in [&made, &read] {
            let decimal = fields.get("d").expect("a field");
            assert_eq!(decimal.class(), Some(Representative::Decimal));
            assert_eq!(decimal.dtype(), None);
            assert_eq!(decimal.shown(), "Decimal");
        }
        let stored = read.physical().expect("two names");
        assert_eq!(stored.get("t").map(Field::shown), Some("Int64".to_owned()));
    }

    /// An `Array` of no known width keeps its class, which says what it holds: an `Array` of
    /// `Boolean` or `Null` gives another dtype beside a null, and one of `Binary` holds `Binary`,
    /// whatever its width.
    #[test]
    fn a_field_of_an_array_of_no_known_width_is_judged_by_its_class() {
        let made = |inner| {
            let array = Field::of_followed("a", Some(Representative::Array(inner)), None);
            assert_eq!(array.dtype(), None);
            Fields::new(vec![array]).expect("one name")
        };

        for inner in [Inner::Boolean, Inner::Null] {
            assert_eq!(
                mistyped_field("Expr.add", &made(inner)).map(|(path, _)| path),
                Some("a".to_owned())
            );
        }
        assert_eq!(mistyped_field("Expr.add", &made(Inner::Int64)), None);
        assert_eq!(made(Inner::Binary).holds_binary(), Some(true));
        assert_eq!(made(Inner::Int64).holds_binary(), Some(false));
    }

    #[test]
    fn two_fields_of_one_name_are_refused_with_the_name() {
        let fields = vec![
            Field::of_class("x", None),
            Field::of_class("y", None),
            Field::of_class("x", None),
        ];

        let error = Fields::new(fields).expect_err("a name repeated is refused");

        assert_eq!(error.name(), "x");
        assert_eq!(
            error.to_string(),
            "two `Struct` fields would be named \"x\"; give each field its own name"
        );
    }

    #[test]
    fn categories_are_held_as_the_class_holds_them() {
        let categories = Dtype::Categorical(Categories::global());
        let held = |class, width| dtype_of_categories(class, &categories, width);
        assert_eq!(
            held(Representative::Categorical, None),
            Some(categories.clone())
        );
        assert_eq!(
            held(Representative::List(Inner::Categorical), None),
            Some(Dtype::List(Box::new(categories.clone())))
        );
        assert_eq!(
            held(Representative::Array(Inner::Categorical), Some(2)),
            Some(Dtype::Array(Box::new(categories.clone()), 2))
        );
        assert_eq!(held(Representative::Array(Inner::Categorical), None), None);
        assert_eq!(held(Representative::String, None), None);
    }

    #[test]
    fn fields_of_which_nothing_is_known_are_not_shown_to_be_the_same() {
        let one = |field| Fields::new(vec![field]).expect("one name");
        let nothing = one(Field::of_class("x", None));
        let listed = one(Field::of_dtype(
            "x",
            &Dtype::List(Box::new(unknown_dtype())),
        ));
        let holds_nothing = one(Field::of_dtype("s", &nothing.dtype()));
        for fields in [&nothing, &listed, &holds_nothing] {
            assert_eq!(fields, &fields.clone());
            assert!(!fields.are_shown_as(&fields.clone()), "{fields:?}");
        }
        let of_a_class = one(Field::of_followed(
            "x",
            Some(Representative::Datetime),
            None,
        ));
        let in_full = one(Field::of_dtype("x", &Dtype::Int64));
        for fields in [
            &of_a_class,
            &in_full,
            &one(Field::of_dtype("s", &in_full.dtype())),
        ] {
            assert!(fields.are_shown_as(&fields.clone()), "{fields:?}");
        }
        assert!(!in_full.are_shown_as(&of_a_class));
    }
}
