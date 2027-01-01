//! The dtypes the tables of allowed combinations are made for, and the dtype a result is.
//! How the tables write a dtype is [`table`](super::table)'s.

use dageist_engine_contract::{Categories, Dtype, EnumCategories, Field, TimeUnit};

/// An inner dtype that a list or an array of a class holds: a scalar dtype or `Struct`.
///
/// It is the class of a scalar dtype of the tables or [`Representative::Struct`], so a nested
/// class of one level is made of each of these, and no list or array is held by another: a nested
/// class holds no deeper nesting of lists and arrays. The fields of a `Struct` are no part of the
/// class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Inner {
    /// `Int8`.
    Int8,
    /// `Int16`.
    Int16,
    /// `Int32`.
    Int32,
    /// `Int64`.
    Int64,
    /// `Int128`.
    Int128,
    /// `UInt8`.
    UInt8,
    /// `UInt16`.
    UInt16,
    /// `UInt32`.
    UInt32,
    /// `UInt64`.
    UInt64,
    /// `UInt128`.
    UInt128,
    /// `Float16`.
    Float16,
    /// `Float32`.
    Float32,
    /// `Float64`.
    Float64,
    /// `String`.
    String,
    /// `Binary`.
    Binary,
    /// `Categorical`.
    Categorical,
    /// `Enum`.
    Enum,
    /// `Boolean`.
    Boolean,
    /// `Date`.
    Date,
    /// `Time`.
    Time,
    /// `Datetime` without a time zone.
    Datetime,
    /// `Datetime` with a time zone.
    DatetimeZoned,
    /// `Duration`.
    Duration,
    /// `Null`.
    Null,
    /// `Decimal`.
    Decimal,
    /// `Struct`.
    Struct,
}

impl Inner {
    /// Every inner dtype of a class, in the order the tables list them.
    pub const ALL: [Self; 26] = [
        Self::Int8,
        Self::Int16,
        Self::Int32,
        Self::Int64,
        Self::Int128,
        Self::UInt8,
        Self::UInt16,
        Self::UInt32,
        Self::UInt64,
        Self::UInt128,
        Self::Float16,
        Self::Float32,
        Self::Float64,
        Self::String,
        Self::Binary,
        Self::Categorical,
        Self::Enum,
        Self::Boolean,
        Self::Date,
        Self::Time,
        Self::Datetime,
        Self::DatetimeZoned,
        Self::Duration,
        Self::Null,
        Self::Decimal,
        Self::Struct,
    ];

    /// The class of the inner dtype itself.
    #[must_use]
    pub const fn class(self) -> Representative {
        match self {
            Self::Int8 => Representative::Int8,
            Self::Int16 => Representative::Int16,
            Self::Int32 => Representative::Int32,
            Self::Int64 => Representative::Int64,
            Self::Int128 => Representative::Int128,
            Self::UInt8 => Representative::UInt8,
            Self::UInt16 => Representative::UInt16,
            Self::UInt32 => Representative::UInt32,
            Self::UInt64 => Representative::UInt64,
            Self::UInt128 => Representative::UInt128,
            Self::Float16 => Representative::Float16,
            Self::Float32 => Representative::Float32,
            Self::Float64 => Representative::Float64,
            Self::String => Representative::String,
            Self::Binary => Representative::Binary,
            Self::Categorical => Representative::Categorical,
            Self::Enum => Representative::Enum,
            Self::Boolean => Representative::Boolean,
            Self::Date => Representative::Date,
            Self::Time => Representative::Time,
            Self::Datetime => Representative::Datetime,
            Self::DatetimeZoned => Representative::DatetimeZoned,
            Self::Duration => Representative::Duration,
            Self::Null => Representative::Null,
            Self::Decimal => Representative::Decimal,
            Self::Struct => Representative::Struct,
        }
    }

    /// The inner dtype the class `class` is, if it is one a list or an array holds.
    #[must_use]
    pub fn of_class(class: Representative) -> Option<Self> {
        Self::ALL.into_iter().find(|inner| inner.class() == class)
    }

    /// The inner dtype that `dtype` is, if it is one the tables cover.
    #[must_use]
    pub fn of(dtype: &Dtype) -> Option<Self> {
        Self::of_class(Representative::of(dtype)?)
    }
}

/// The width the tables measured arrays at.
pub(super) const MEASURED_WIDTH: usize = 2;

/// The categories of the `Enum` the tables were measured on: each string that the columns of the
/// tables, the grids and the campaign hold where a value is read as a category, so that a line
/// says what Polars takes of the dtype and not of a value outside the categories.
pub const MEASURED_CATEGORIES: [&str; 7] = ["1", "3", "1d", "2d", "a", "b", "c"];

/// One of the representative dtypes the tables cover: every integer and float width, `String`,
/// `Binary`, `Categorical`, `Enum`, `Boolean`, `Date`, `Time`, `Datetime` with and without a time
/// zone, `Duration`, `Null`, `Decimal`, `Struct`, and a `List` and an `Array` of each of them.
///
/// A dtype that has parameters stands for its whole class: a `Datetime` of any
/// time unit and no zone is [`Representative::Datetime`], a `Decimal` of
/// any precision is [`Representative::Decimal`], a `Categorical` and an `Enum` of any categories
/// are [`Representative::Categorical`] and [`Representative::Enum`], and an `Array` of any width
/// is the array of its inner dtype. Polars treats the members of a class alike, and the tables were
/// measured on one of them, [`Representative::example_dtype`], which they write as
/// [`Representative::name`]. A list or an array of a list or an array has no class. The class of a
/// `Struct`, and of a `List` or an `Array` of `Struct`, says no field: the tables measured each on
/// the fields of [`example_dtype`](Representative::example_dtype), which are the fields of no
/// value of a caller ([`ResultDtype::with_element_struct`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Representative {
    /// `Int8`.
    Int8,
    /// `Int16`.
    Int16,
    /// `Int32`.
    Int32,
    /// `Int64`.
    Int64,
    /// `Int128`.
    Int128,
    /// `UInt8`.
    UInt8,
    /// `UInt16`.
    UInt16,
    /// `UInt32`.
    UInt32,
    /// `UInt64`.
    UInt64,
    /// `UInt128`.
    UInt128,
    /// `Float16`.
    Float16,
    /// `Float32`.
    Float32,
    /// `Float64`.
    Float64,
    /// `String`.
    String,
    /// `Binary`.
    Binary,
    /// `Categorical`.
    Categorical,
    /// `Enum`.
    Enum,
    /// `Boolean`.
    Boolean,
    /// `Date`.
    Date,
    /// `Time`.
    Time,
    /// `Datetime` without a time zone.
    Datetime,
    /// `Datetime` with a time zone.
    DatetimeZoned,
    /// `Duration`.
    Duration,
    /// `Null`.
    Null,
    /// `Struct`.
    Struct,
    /// `Decimal`.
    Decimal,
    /// A `List` of a scalar dtype or of `Struct`.
    List(Inner),
    /// An `Array` of a scalar dtype or of `Struct`, of any width.
    Array(Inner),
}

impl Representative {
    /// The classes the tables hold lines for, in the order they list them: the scalar dtypes,
    /// the list of an integer and of `String`, `Struct`, an array of integers and `Decimal`.
    /// A list or an array of another inner dtype is judged as the one of these that stands for
    /// it, where an ordinary method does not tell them apart.
    pub const MEASURED: [Self; 29] = [
        Self::Int8,
        Self::Int16,
        Self::Int32,
        Self::Int64,
        Self::Int128,
        Self::UInt8,
        Self::UInt16,
        Self::UInt32,
        Self::UInt64,
        Self::UInt128,
        Self::Float16,
        Self::Float32,
        Self::Float64,
        Self::String,
        Self::Binary,
        Self::Categorical,
        Self::Enum,
        Self::Boolean,
        Self::Date,
        Self::Time,
        Self::Datetime,
        Self::DatetimeZoned,
        Self::Duration,
        Self::Null,
        Self::List(Inner::Int64),
        Self::List(Inner::String),
        Self::Struct,
        Self::Array(Inner::Int64),
        Self::Decimal,
    ];

    /// Every class: those the tables hold lines for first, then the list and the array of each
    /// other inner dtype.
    pub const ALL: [Self; 78] = {
        let mut all = [Self::Int8; 78];
        let mut at = 0;
        while at < Self::MEASURED.len() {
            all[at] = Self::MEASURED[at];
            at += 1;
        }
        let mut inner = 0;
        while inner < Inner::ALL.len() {
            let element = Inner::ALL[inner];
            if !matches!(element, Inner::Int64 | Inner::String) {
                all[at] = Self::List(element);
                at += 1;
            }
            inner += 1;
        }
        let mut inner = 0;
        while inner < Inner::ALL.len() {
            let element = Inner::ALL[inner];
            if !matches!(element, Inner::Int64) {
                all[at] = Self::Array(element);
                at += 1;
            }
            inner += 1;
        }
        all
    };

    /// The class of `dtype`, if it is one of the representative classes.
    #[must_use]
    pub fn of(dtype: &Dtype) -> Option<Self> {
        Some(match dtype {
            Dtype::Int8 => Self::Int8,
            Dtype::Int16 => Self::Int16,
            Dtype::Int32 => Self::Int32,
            Dtype::Int64 => Self::Int64,
            Dtype::Int128 => Self::Int128,
            Dtype::UInt8 => Self::UInt8,
            Dtype::UInt16 => Self::UInt16,
            Dtype::UInt32 => Self::UInt32,
            Dtype::UInt64 => Self::UInt64,
            Dtype::UInt128 => Self::UInt128,
            Dtype::Float16 => Self::Float16,
            Dtype::Float32 => Self::Float32,
            Dtype::Float64 => Self::Float64,
            Dtype::String => Self::String,
            Dtype::Binary => Self::Binary,
            Dtype::Categorical(_) => Self::Categorical,
            Dtype::Enum(_) => Self::Enum,
            Dtype::Boolean => Self::Boolean,
            Dtype::Date => Self::Date,
            Dtype::Time => Self::Time,
            Dtype::Datetime(_, None) => Self::Datetime,
            Dtype::Datetime(_, Some(_)) => Self::DatetimeZoned,
            Dtype::Duration(_) => Self::Duration,
            Dtype::Null => Self::Null,
            Dtype::List(inner) => Self::List(Inner::of(inner)?),
            Dtype::Struct(_) => Self::Struct,
            Dtype::Array(inner, _) => Self::Array(Inner::of(inner)?),
            Dtype::Decimal(..) => Self::Decimal,
            Dtype::Unclassified { .. } => return None,
        })
    }

    /// Whether a dtype of this class holds categories, in itself or in its inner dtype.
    #[must_use]
    pub const fn holds_categories(self) -> bool {
        match self {
            Self::Categorical | Self::Enum => true,
            Self::List(inner) | Self::Array(inner) => {
                matches!(inner, Inner::Categorical | Inner::Enum)
            }
            _ => false,
        }
    }

    /// Whether a dtype of this class holds a time unit, a time zone, a precision or categories,
    /// in itself or in its inner dtype, or an inner `Struct` of fields, that the class does not
    /// say: the tables measured it on one, and a column of the class may hold another.
    #[must_use]
    pub const fn holds_a_part_the_class_does_not_say(self) -> bool {
        match self {
            Self::Datetime | Self::DatetimeZoned | Self::Duration | Self::Decimal => true,
            Self::Categorical | Self::Enum => true,
            Self::List(inner) | Self::Array(inner) => matches!(
                inner,
                Inner::Datetime
                    | Inner::DatetimeZoned
                    | Inner::Duration
                    | Inner::Decimal
                    | Inner::Categorical
                    | Inner::Enum
                    | Inner::Struct
            ),
            _ => false,
        }
    }

    /// The example dtype the tables were measured on for this class.
    #[must_use]
    pub fn example_dtype(self) -> Dtype {
        match self {
            Self::Int8 => Dtype::Int8,
            Self::Int16 => Dtype::Int16,
            Self::Int32 => Dtype::Int32,
            Self::Int64 => Dtype::Int64,
            Self::Int128 => Dtype::Int128,
            Self::UInt8 => Dtype::UInt8,
            Self::UInt16 => Dtype::UInt16,
            Self::UInt32 => Dtype::UInt32,
            Self::UInt64 => Dtype::UInt64,
            Self::UInt128 => Dtype::UInt128,
            Self::Float16 => Dtype::Float16,
            Self::Float32 => Dtype::Float32,
            Self::Float64 => Dtype::Float64,
            Self::String => Dtype::String,
            Self::Binary => Dtype::Binary,
            Self::Categorical => Dtype::Categorical(Categories::global()),
            Self::Enum => Dtype::Enum(EnumCategories::listed_of(
                MEASURED_CATEGORIES.map(str::to_owned).to_vec(),
            )),
            Self::Boolean => Dtype::Boolean,
            Self::Date => Dtype::Date,
            Self::Time => Dtype::Time,
            Self::Datetime => Dtype::Datetime(TimeUnit::Microseconds, None),
            Self::DatetimeZoned => Dtype::Datetime(TimeUnit::Microseconds, Some("UTC".to_owned())),
            Self::Duration => Dtype::Duration(TimeUnit::Microseconds),
            Self::Null => Dtype::Null,
            Self::Struct => Dtype::Struct(vec![
                Field::new("x", Dtype::Int64),
                Field::new("y", Dtype::String),
            ]),
            Self::Decimal => Dtype::Decimal(10, 2),
            Self::List(inner) => Dtype::List(Box::new(inner.class().example_dtype())),
            Self::Array(inner) => {
                Dtype::Array(Box::new(inner.class().example_dtype()), MEASURED_WIDTH)
            }
        }
    }

    /// Whether this class is a `List` or an `Array` of `Struct`.
    #[must_use]
    pub const fn is_of_structs(self) -> bool {
        matches!(self, Self::List(Inner::Struct) | Self::Array(Inner::Struct))
    }

    /// Whether this class is `Struct`, or a `List` or an `Array` of `Struct`: a value of it holds
    /// fields, which the class does not say.
    #[must_use]
    pub const fn holds_a_struct(self) -> bool {
        matches!(self, Self::Struct) || self.is_of_structs()
    }

    /// The dtype of a value of this class whose `Struct`, itself or its inner dtype, is `fields`.
    /// `None` where the class holds no `Struct`, and for an `Array` whose width `width` does not
    /// say.
    #[must_use]
    pub fn dtype_of_fields(self, fields: Dtype, width: Option<usize>) -> Option<Dtype> {
        match self {
            Self::Struct => Some(fields),
            Self::List(Inner::Struct) => Some(Dtype::List(Box::new(fields))),
            Self::Array(Inner::Struct) => Some(Dtype::Array(Box::new(fields), width?)),
            _ => None,
        }
    }

    /// The inner dtype that a list or an array of this class holds, if it is one.
    #[must_use]
    pub const fn element(self) -> Option<Inner> {
        match self {
            Self::List(inner) | Self::Array(inner) => Some(inner),
            _ => None,
        }
    }

    /// Whether this class is a list or an array.
    #[must_use]
    pub const fn is_nested(self) -> bool {
        matches!(self, Self::List(_) | Self::Array(_))
    }

    /// The class this one is judged as where the tables hold no lines of its own and an ordinary
    /// method judges it as it does another: a list of strings is judged as the list of `String`,
    /// any other list as the list of `Int64`, and any array as the array of `Int64`. A class that
    /// has lines of its own stands for itself.
    #[must_use]
    pub const fn sibling(self) -> Self {
        match self {
            Self::List(Inner::String) => Self::List(Inner::String),
            Self::List(_) => Self::List(Inner::Int64),
            Self::Array(_) => Self::Array(Inner::Int64),
            other => other,
        }
    }
}

/// The lists and arrays of the core inner dtypes besides those the tables hold lines for: an
/// integer, a float, `String`, `Binary`, `Categorical`, `Enum`, `Boolean`, `Date`, `Datetime` and
/// `Struct`.
/// A method that [depends on the inner dtype](super::table::SENSITIVE) is measured on them, and a
/// call that follows another list or array is not judged.
pub const CORE_NESTED: [Representative; 17] = [
    Representative::List(Inner::Float64),
    Representative::List(Inner::Binary),
    Representative::List(Inner::Categorical),
    Representative::List(Inner::Enum),
    Representative::List(Inner::Boolean),
    Representative::List(Inner::Date),
    Representative::List(Inner::Datetime),
    Representative::List(Inner::Struct),
    Representative::Array(Inner::Float64),
    Representative::Array(Inner::String),
    Representative::Array(Inner::Binary),
    Representative::Array(Inner::Categorical),
    Representative::Array(Inner::Enum),
    Representative::Array(Inner::Boolean),
    Representative::Array(Inner::Date),
    Representative::Array(Inner::Datetime),
    Representative::Array(Inner::Struct),
];

/// The dtype a result is, and its class if it has one.
///
/// The dtype is structural: what the walk knows of a time unit, a time zone, a width or the
/// fields of a struct is a part of it, and no word is read out of a name. Where the tables are
/// the source, the dtype is the one they measured the class on,
/// [`Representative::example_dtype`], and a call that is told more replaces that part. How the
/// tables write a dtype is the business of [`table`](super::table), which reads and writes it.
///
/// The class is that of the dtype, `None` for a dtype no class stands for, and `None` where the
/// walk keeps the dtype dynamic ([`without_class`](Self::without_class)). A struct whose fields the
/// walk does not know has the class alone.
///
/// The categories of a `Categorical` or an `Enum` that the tables measured are those of no value,
/// so a result the tables give holds none
/// ([`with_unknown_categories`](Self::with_unknown_categories)). It keeps its shape, which the
/// categories that the walk knows are put in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultDtype {
    form: Form,
}

/// What a result holds of its dtype.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Form {
    /// A dtype, judged as its class unless it is dynamic. It is dynamic only where it has a class
    /// to lose, so that two results that have none are equal when their dtypes are.
    Dtype { dtype: Dtype, dynamic: bool },
    /// A class and no dtype: a struct whose fields are not known, or a `Datetime`, a `Duration`
    /// or a `Decimal` whose time unit, time zone or precision the walk does not follow.
    OfClass(Representative),
    /// A dtype whose categories are not known, with `?` in the place of each `Categorical` and
    /// `Enum` of `shape`, and the class of the dtype, where one stands for it.
    /// Where there is a class, it says that the categories are not known, and there is no dtype.
    /// Where there is none, the dtype is `shape`, which says it.
    UnknownCategories {
        class: Option<Representative>,
        shape: Dtype,
    },
}

/// The `Categorical` or `Enum` inside every `List` and `Array` of `dtype`, which is `dtype`
/// itself where it is one; `None` where the dtype inside holds no categories. A `Struct` holds its
/// categories in its fields, which this does not read: [`holds_categories`] reads them.
#[must_use]
pub fn categorical_of(dtype: &Dtype) -> Option<&Dtype> {
    match dtype {
        Dtype::Categorical(_) | Dtype::Enum(_) => Some(dtype),
        Dtype::List(inner) | Dtype::Array(inner, _) => categorical_of(inner),
        _ => None,
    }
}

/// Whether `dtype` is or holds a `Categorical` or an `Enum`, inside a `List`, an `Array` or a
/// field of a `Struct` at any depth.
#[must_use]
pub fn holds_categories(dtype: &Dtype) -> bool {
    match dtype {
        Dtype::Categorical(_) | Dtype::Enum(_) => true,
        Dtype::List(inner) | Dtype::Array(inner, _) => holds_categories(inner),
        Dtype::Struct(fields) => fields.iter().any(|field| holds_categories(field.dtype())),
        _ => false,
    }
}

/// The `Struct` that `dtype` holds inside a `List` or an `Array`, at any depth; `None` where it
/// holds none there. A `Struct` that is `dtype` itself is none, and so is a field of a `Struct`.
#[must_use]
pub fn inner_struct(dtype: &Dtype) -> Option<&Dtype> {
    let (Dtype::List(inner) | Dtype::Array(inner, _)) = dtype else {
        return None;
    };
    match inner.as_ref() {
        Dtype::Struct(_) => Some(inner),
        other => inner_struct(other),
    }
}

/// `dtype` with `fields` in the place of the `Struct` that it holds inside a `List` or an `Array`.
fn with_inner_struct(dtype: &Dtype, fields: &Dtype) -> Dtype {
    let within = |inner: &Dtype| {
        Box::new(match inner {
            Dtype::Struct(_) => fields.clone(),
            other => with_inner_struct(other, fields),
        })
    };
    match dtype {
        Dtype::List(inner) => Dtype::List(within(inner)),
        Dtype::Array(inner, width) => Dtype::Array(within(inner), *width),
        other => other.clone(),
    }
}

/// What stands for a `Categorical` or an `Enum` whose categories the walk does not know, which it
/// writes `?` as it writes another dtype it does not know.
fn unknown_categories() -> Dtype {
    Dtype::Unclassified {
        name: "?".to_owned(),
        display: "a `Categorical` or an `Enum` of unknown categories".to_owned(),
    }
}

/// Whether `dtype` stands for a `Categorical` or an `Enum` whose categories the walk does not know.
pub(super) fn is_of_unknown_categories(dtype: &Dtype) -> bool {
    *dtype == unknown_categories()
}

/// `dtype` with [`unknown_categories`] in the place of every `Categorical` and `Enum` it holds.
fn without_categories(dtype: &Dtype) -> Dtype {
    match dtype {
        Dtype::Categorical(_) | Dtype::Enum(_) => unknown_categories(),
        Dtype::List(inner) => Dtype::List(Box::new(without_categories(inner))),
        Dtype::Array(inner, width) => Dtype::Array(Box::new(without_categories(inner)), *width),
        Dtype::Struct(fields) => Dtype::Struct(
            fields
                .iter()
                .map(|field| Field::new(field.name(), without_categories(field.dtype())))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `dtype` with `categories` in the place of the `Categorical` or `Enum` inside every `List` and
/// `Array` of it, one of unknown categories among them.
fn with_categories(dtype: &Dtype, categories: &Dtype) -> Dtype {
    match dtype {
        Dtype::Categorical(_) | Dtype::Enum(_) => categories.clone(),
        Dtype::List(inner) => Dtype::List(Box::new(with_categories(inner, categories))),
        Dtype::Array(inner, width) => {
            Dtype::Array(Box::new(with_categories(inner, categories)), *width)
        }
        other if *other == unknown_categories() => categories.clone(),
        other => other.clone(),
    }
}

impl ResultDtype {
    /// The result that is `dtype`, of the class `dtype` has, if it has one.
    #[must_use]
    pub const fn of_dtype(dtype: Dtype) -> Self {
        Self {
            form: Form::Dtype {
                dtype,
                dynamic: false,
            },
        }
    }

    /// The result that is the dtype the tables measured `class` on.
    #[must_use]
    pub fn of_class(class: Representative) -> Self {
        Self::of_dtype(class.example_dtype())
    }

    /// The result that is a struct whose fields are not known.
    #[must_use]
    pub const fn struct_of_unknown_fields() -> Self {
        Self::of_class_alone(Representative::Struct)
    }

    /// The result that is of `class` and whose dtype is not known: where the class is one whose
    /// dtype holds a unit, a zone or a precision that the walk does not follow, or the fields of a
    /// struct.
    #[must_use]
    pub const fn of_class_alone(class: Representative) -> Self {
        Self {
            form: Form::OfClass(class),
        }
    }

    /// The same dtype with no class: where the walk holds a numeric literal without an explicit
    /// dtype, which Polars keeps dynamic, so that what the tables say of the class is not said of
    /// it.
    #[must_use]
    pub fn without_class(self) -> Self {
        match self.form {
            Form::Dtype { dtype, .. } => Self {
                // A dtype that has no class is held dynamic already: the one fact is kept one way.
                form: Form::Dtype {
                    dynamic: Representative::of(&dtype).is_some(),
                    dtype,
                },
            },
            // No numeric literal is of categories.
            Form::OfClass(_) | Form::UnknownCategories { .. } => self,
        }
    }

    /// The same result with `fields` in the place of the `Struct` that it holds inside a `List`
    /// or an `Array`, which the tables give as the `Struct` that they measured. Where `fields` is
    /// `None`, the fields are not known: a class alone says a `List` or an `Array` of `Struct`,
    /// and a dtype of no class holds `?` in the place of the `Struct`. A class alone whose fields
    /// are given is a `List` of them, and an `Array` of them where `width` says its width. A
    /// result that holds no inner `Struct` is as it is.
    #[must_use]
    pub fn with_element_struct(self, fields: Option<&Dtype>, width: Option<usize>) -> Self {
        let shape = match &self.form {
            Form::OfClass(class) if class.is_of_structs() => {
                return fields
                    .and_then(|fields| class.dtype_of_fields(fields.clone(), width))
                    .map_or(self, Self::of_dtype);
            }
            Form::OfClass(_) => return self,
            Form::Dtype { dtype, .. } | Form::UnknownCategories { shape: dtype, .. } => dtype,
        };
        if inner_struct(shape).is_none() {
            return self;
        }
        match (fields, self.class()) {
            (Some(fields), _) => Self::of_dtype(with_inner_struct(shape, fields)),
            (None, Some(class)) => Self::of_class_alone(class),
            (None, None) => {
                Self::of_dtype(with_inner_struct(shape, &super::spelling::unknown_dtype()))
            }
        }
    }

    /// The same result with the categories of no `Categorical` or `Enum` that it holds: what the
    /// tables give, which they measured on one set of categories.
    #[must_use]
    pub fn with_unknown_categories(self) -> Self {
        match &self.form {
            Form::Dtype { dtype, .. } if holds_categories(dtype) => Self {
                form: Form::UnknownCategories {
                    class: self.class(),
                    shape: without_categories(dtype),
                },
            },
            _ => self,
        }
    }

    /// The same result with `categories`, the `Categorical` or `Enum` of the values, in the place
    /// of each one that it holds, inside every `List` and `Array`. A class alone is given them in
    /// the dtype the tables measured it on, and a result that holds no categories is as it is.
    #[must_use]
    pub fn with_known_categories(&self, categories: &Dtype) -> Self {
        let held = match &self.form {
            Form::Dtype { dtype, .. } | Form::UnknownCategories { shape: dtype, .. } => {
                dtype.clone()
            }
            Form::OfClass(class) if class.holds_categories() => class.example_dtype(),
            Form::OfClass(_) => return self.clone(),
        };
        let given = with_categories(&held, categories);
        if categorical_of(&given).is_some() {
            Self::of_dtype(given)
        } else {
            self.clone()
        }
    }

    /// The dtype as far as its form goes, to read a width or an inner dtype from: that of a
    /// result of unknown categories holds `?` in their place.
    #[must_use]
    pub const fn shape(&self) -> Option<&Dtype> {
        match &self.form {
            Form::Dtype { dtype, .. } | Form::UnknownCategories { shape: dtype, .. } => Some(dtype),
            Form::OfClass(_) => None,
        }
    }

    /// The same result with `shape`, a dtype made of what [`shape`](Self::shape) gives, in place of
    /// its own, and its categories known or not as they were: what a function that gathers arrays
    /// of one width gives.
    #[must_use]
    pub fn of_shape(&self, shape: Dtype) -> Self {
        match &self.form {
            Form::UnknownCategories { class, .. } => Self {
                form: Form::UnknownCategories {
                    class: *class,
                    shape,
                },
            },
            _ => Self::of_dtype(shape),
        }
    }

    /// The dtype, `None` where only its class is known.
    #[must_use]
    pub const fn dtype(&self) -> Option<&Dtype> {
        match &self.form {
            Form::Dtype { dtype, .. }
            | Form::UnknownCategories {
                class: None,
                shape: dtype,
            } => Some(dtype),
            Form::OfClass(_) | Form::UnknownCategories { .. } => None,
        }
    }

    /// The dtype held, `None` where only its class is known.
    #[must_use]
    pub fn into_dtype(self) -> Option<Dtype> {
        self.dtype().cloned()
    }

    /// The representative class of the dtype, if it has one. Where a result
    /// has none, an expression that continues from it cannot be asked about.
    #[must_use]
    pub fn class(&self) -> Option<Representative> {
        match &self.form {
            Form::Dtype { dtype, dynamic } => {
                (!dynamic).then(|| Representative::of(dtype)).flatten()
            }
            Form::OfClass(class) => Some(*class),
            Form::UnknownCategories { class, .. } => *class,
        }
    }

    /// Whether the dtype is a `Datetime`, with a time zone or not.
    #[must_use]
    pub const fn is_datetime(&self) -> bool {
        matches!(self.dtype(), Some(Dtype::Datetime(..)))
    }

    /// The array of `width` that a slice of an array makes where `as_array` is set, from the
    /// list of the same inner dtype that the tables measured it as; `None` where this is no list.
    #[must_use]
    pub fn made_an_array_of_width(&self, width: usize) -> Option<Self> {
        match &self.form {
            Form::Dtype {
                dtype: Dtype::List(inner),
                dynamic,
            } => Some(Self {
                form: Form::Dtype {
                    dtype: Dtype::Array(inner.clone(), width),
                    dynamic: *dynamic,
                },
            }),
            Form::UnknownCategories {
                class,
                shape: Dtype::List(inner),
            } => Some(Self {
                form: Form::UnknownCategories {
                    class: match class {
                        Some(Representative::List(element)) => {
                            Some(Representative::Array(*element))
                        }
                        _ => None,
                    },
                    shape: Dtype::Array(inner.clone(), width),
                },
            }),
            Form::OfClass(Representative::List(Inner::Struct)) => {
                Some(Self::of_class_alone(Representative::Array(Inner::Struct)))
            }
            _ => None,
        }
    }

    /// The dtype for an array of `width`, where this is an array as the tables measured it, at
    /// the width they measured arrays at; any other dtype as it is.
    #[must_use]
    pub fn of_width(&self, width: usize) -> Self {
        match (&self.form, self.class()) {
            (
                Form::Dtype {
                    dtype: Dtype::Array(inner, MEASURED_WIDTH),
                    dynamic,
                },
                Some(Representative::Array(_)),
            ) => Self {
                form: Form::Dtype {
                    dtype: Dtype::Array(inner.clone(), width),
                    dynamic: *dynamic,
                },
            },
            (
                Form::UnknownCategories {
                    class,
                    shape: Dtype::Array(inner, MEASURED_WIDTH),
                },
                Some(Representative::Array(_)),
            ) => Self {
                form: Form::UnknownCategories {
                    class: *class,
                    shape: Dtype::Array(inner.clone(), width),
                },
            },
            _ => self.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Inner, MEASURED_WIDTH, Representative, ResultDtype};
    use dageist_engine_contract::{Dtype, TimeUnit};

    #[test]
    fn every_class_is_the_class_of_the_dtype_the_tables_measured_it_on() {
        for class in Representative::ALL {
            let result = ResultDtype::of_class(class);
            assert_eq!(result.dtype(), Some(&class.example_dtype()), "{class:?}");
            assert_eq!(result.class(), Some(class), "{class:?}");
            assert_eq!(
                ResultDtype::of_dtype(class.example_dtype()),
                result,
                "{class:?}"
            );
        }
    }

    #[test]
    fn a_result_has_the_class_of_its_dtype_and_none_where_no_class_stands_for_it() {
        let datetime = |unit, zone: Option<&str>| {
            ResultDtype::of_dtype(Dtype::Datetime(unit, zone.map(str::to_owned)))
        };
        assert_eq!(
            datetime(TimeUnit::Nanoseconds, None).class(),
            Some(Representative::Datetime)
        );
        assert_eq!(
            datetime(TimeUnit::Milliseconds, Some("Europe/Berlin")).class(),
            Some(Representative::DatetimeZoned)
        );
        let nested = Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Float64))));
        assert_eq!(ResultDtype::of_dtype(nested).class(), None);
        let unclassified = Dtype::Unclassified {
            name: "Object".to_owned(),
            display: "object".to_owned(),
        };
        assert_eq!(ResultDtype::of_dtype(unclassified).class(), None);
        assert_eq!(
            ResultDtype::of_dtype(Dtype::List(Box::new(Dtype::Datetime(
                TimeUnit::Nanoseconds,
                None
            ))))
            .class(),
            Some(Representative::List(Inner::Datetime))
        );
    }

    #[test]
    fn a_dynamic_dtype_keeps_its_dtype_and_loses_its_class() {
        let dynamic = ResultDtype::of_class(Representative::Int64).without_class();
        assert_eq!(dynamic.dtype(), Some(&Dtype::Int64));
        assert_eq!(dynamic.class(), None);
        assert_ne!(dynamic, ResultDtype::of_class(Representative::Int64));
    }

    #[test]
    fn a_dtype_that_has_no_class_is_the_same_result_dynamic_or_not() {
        let nested = Dtype::List(Box::new(Dtype::List(Box::new(Dtype::Float64))));
        let result = ResultDtype::of_dtype(nested);
        assert_eq!(result.clone().without_class(), result);
    }

    #[test]
    fn a_struct_of_unknown_fields_has_a_class_and_no_dtype() {
        let unknown = ResultDtype::struct_of_unknown_fields();
        assert_eq!(unknown.dtype(), None);
        assert_eq!(unknown.class(), Some(Representative::Struct));
        assert_eq!(unknown.clone().without_class(), unknown);
        assert_eq!(unknown.of_width(5), unknown);
    }

    #[test]
    fn only_an_array_at_the_measured_width_is_given_another_width() {
        let measured = ResultDtype::of_class(Representative::Array(Inner::DatetimeZoned));
        assert_eq!(
            measured.of_width(5).dtype(),
            Some(&Dtype::Array(
                Box::new(Dtype::Datetime(
                    TimeUnit::Microseconds,
                    Some("UTC".to_owned())
                )),
                5
            ))
        );
        assert_eq!(measured.of_width(5).class(), measured.class());
        assert_eq!(measured.of_width(MEASURED_WIDTH), measured);
        let other = ResultDtype::of_dtype(Dtype::Array(Box::new(Dtype::Int64), 7));
        assert_eq!(other.of_width(3), other);
        let list = ResultDtype::of_class(Representative::List(Inner::Int64));
        assert_eq!(list.of_width(3), list);
        let scalar = ResultDtype::of_class(Representative::Int64);
        assert_eq!(scalar.of_width(3), scalar);
    }

    #[test]
    fn a_list_is_made_an_array_of_the_width_it_is_sliced_to() {
        let list = ResultDtype::of_class(Representative::List(Inner::Int64));
        assert_eq!(
            list.made_an_array_of_width(0)
                .and_then(ResultDtype::into_dtype),
            Some(Dtype::Array(Box::new(Dtype::Int64), 0))
        );
        let scalar = ResultDtype::of_class(Representative::Int64);
        assert_eq!(scalar.made_an_array_of_width(1), None);
    }

    #[test]
    fn a_datetime_of_any_time_unit_and_time_zone_is_one_and_no_other_class_is() {
        assert!(ResultDtype::of_class(Representative::Datetime).is_datetime());
        assert!(ResultDtype::of_class(Representative::DatetimeZoned).is_datetime());
        assert!(!ResultDtype::of_class(Representative::Duration).is_datetime());
        assert!(!ResultDtype::of_class(Representative::List(Inner::Datetime)).is_datetime());
        assert!(!ResultDtype::struct_of_unknown_fields().is_datetime());
    }
}
