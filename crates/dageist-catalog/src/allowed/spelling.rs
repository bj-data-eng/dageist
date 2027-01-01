//! How the tables write an outcome and a dtype, and the options of a call.
//!
//! This is the one place that writes or reads them. The library reads the tables with it, and so
//! does the build script that packs their committed text into the copy the library embeds.

use std::fmt;

use dageist_engine_contract::{Dtype, Field, Stage, TimeUnit};

use super::dtype::{Inner, Representative, ResultDtype};

/// How many values an expression gives for the values of one group, or of the whole
/// table: measured on three rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultLength {
    /// A scalar: the expression is an aggregation.
    Scalar,
    /// A value for every row: as many values as the table, or the group, has rows.
    FrameLength,
    /// Another number of values, which the data or the arguments decide: the rows that pass a
    /// filter, the first `n` of them, the values of a range. It is neither a scalar nor one
    /// value per row, so a context that takes only those refuses it. [`Count`](super::Count) says
    /// what is known of the number.
    Counted,
}

impl ResultLength {
    /// Every result length.
    pub const ALL: [Self; 3] = [Self::Scalar, Self::FrameLength, Self::Counted];

    /// The word the tables use.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Scalar => "one",
            Self::FrameLength => "many",
            Self::Counted => "counted",
        }
    }

    /// The result length the tables write as `word`.
    #[must_use]
    pub fn from_name(word: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|result_length| result_length.name() == word)
    }
}

/// What an allowed combination gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Produces {
    /// The dtype of the value.
    pub result: ResultDtype,
    /// How many values it is.
    pub result_length: ResultLength,
}

/// Why Polars refused a combination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reason {
    /// Where Polars refused it.
    pub stage: Stage,
    /// Polars' message, with its context removed and the whitespace of its
    /// lines made single spaces.
    pub text: String,
}

/// What Polars did with a combination, built on a few rows including a null
/// and on an empty table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Schema resolution and execution succeeded. A step gives no single
    /// value, so it produces nothing.
    Allowed(Option<Produces>),
    /// Polars refused it.
    Refused(Reason),
}

impl fmt::Display for Outcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allowed(None) => formatter.write_str("allowed -"),
            Self::Allowed(Some(produces)) => write!(
                formatter,
                "allowed {} {}",
                produces.result,
                produces.result_length.name()
            ),
            Self::Refused(reason) => {
                write!(
                    formatter,
                    "refused {}: {}",
                    reason.stage.name(),
                    reason.text
                )
            }
        }
    }
}

impl Outcome {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if let Some(rest) = text.strip_prefix("allowed ") {
            if rest == "-" {
                return Ok(Self::Allowed(None));
            }
            let (result, result_length) = rest
                .rsplit_once(' ')
                .ok_or_else(|| format!("{text:?} gives no result length"))?;
            let result_length = ResultLength::from_name(result_length)
                .ok_or_else(|| format!("{result_length:?} is not a result length"))?;
            let result = if result == STRUCT_OF_UNKNOWN_FIELDS {
                Some(ResultDtype::struct_of_unknown_fields())
            } else {
                read_dtype(result).map(ResultDtype::of_dtype)
            }
            .ok_or_else(|| format!("{result:?} is not a dtype the tables write"))?;
            return Ok(Self::Allowed(Some(Produces {
                result,
                result_length,
            })));
        }
        let rest = text
            .strip_prefix("refused ")
            .ok_or_else(|| format!("{text:?} is neither allowed nor refused"))?;
        let (stage, reason) = rest
            .split_once(": ")
            .ok_or_else(|| format!("{text:?} gives no reason"))?;
        let stage = match stage {
            "schema" => Stage::SchemaResolution,
            "rows" => Stage::Execution,
            "empty" => Stage::EmptyExecution,
            other => return Err(format!("{other:?} is not a stage")),
        };
        Ok(Self::Refused(Reason {
            stage,
            text: reason.to_owned(),
        }))
    }
}

/// What a line of the context table measured of an entry in a context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExpressionEnd {
    /// The expression goes on from the entry, with the neutral continuation the
    /// context needs: a test for a value where a `Boolean` is required, a
    /// cast to the key's dtype in a join key, the first value of a group in a
    /// pivot's aggregate. Whether the entry may stand there at all.
    Continues,
    /// The expression ends at the entry, as it is. Whether the entry may end an
    /// expression there.
    Ends,
}

impl ExpressionEnd {
    /// Both measurements, in the order the tables list them.
    pub const ALL: [Self; 2] = [Self::Continues, Self::Ends];

    /// The word the tables use.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Continues => "continues",
            Self::Ends => "ends",
        }
    }

    pub(crate) fn from_name(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|expression_end| expression_end.name() == name)
            .ok_or_else(|| format!("{name:?} is neither continues nor ends"))
    }
}

/// The options a field writes, each as `name=word`, apart. A word may hold a comma, as the name
/// of a dtype does (`Datetime(us, UTC)`), so a comma separates two options only where what
/// follows it is the name of one, written `name=`.
pub(crate) fn split_options(field: &str) -> Vec<&str> {
    let mut options = Vec::new();
    let mut start = 0;
    let bytes = field.as_bytes();
    for at in 0..bytes.len() {
        if !field[at..].starts_with(", ") {
            continue;
        }
        let rest = &field[at + 2..];
        let name = rest.find('=').is_some_and(|end| {
            end > 0
                && rest[..end]
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'_')
        });
        if name {
            options.push(&field[start..at]);
            start = at + 2;
        }
    }
    options.push(&field[start..]);
    options
}

// How the tables write a dtype. This is the one place that writes or reads it: Polars' own name,
// with the parameters spelled out and no symbol outside ASCII, such as `Datetime(us, UTC)`,
// `Duration(ns)`, `List(Int64)`, `Array(Int64, 2)` and `Struct(x: Int64, y: String)`. A dtype the
// walk does not know is written `?`, a struct whose fields it does not know `Struct`, and a dtype
// the backend names and the catalogue has no class for by that name alone, such as `Object`. A
// `Categorical` and an `Enum` are written with no categories, as `Categorical` and `Enum`.
// A field's name is written as it is, unless it holds the `: ` that ends it, or starts with a
// quotation mark: then it is quoted, and a quotation mark or a backslash in it is escaped with a
// backslash. Execution's diagnostics spell a dtype as `Dtype`'s display does, and a document as
// the contract's document dtype does; neither is read or written here.

impl Inner {
    /// The name of the list of it that the tables write.
    const fn list_name(self) -> &'static str {
        match self {
            Self::Int8 => "List(Int8)",
            Self::Int16 => "List(Int16)",
            Self::Int32 => "List(Int32)",
            Self::Int64 => "List(Int64)",
            Self::Int128 => "List(Int128)",
            Self::UInt8 => "List(UInt8)",
            Self::UInt16 => "List(UInt16)",
            Self::UInt32 => "List(UInt32)",
            Self::UInt64 => "List(UInt64)",
            Self::UInt128 => "List(UInt128)",
            Self::Float16 => "List(Float16)",
            Self::Float32 => "List(Float32)",
            Self::Float64 => "List(Float64)",
            Self::String => "List(String)",
            Self::Binary => "List(Binary)",
            Self::Categorical => "List(Categorical)",
            Self::Enum => "List(Enum)",
            Self::Boolean => "List(Boolean)",
            Self::Date => "List(Date)",
            Self::Time => "List(Time)",
            Self::Datetime => "List(Datetime(us))",
            Self::DatetimeZoned => "List(Datetime(us, UTC))",
            Self::Duration => "List(Duration(us))",
            Self::Null => "List(Null)",
            Self::Decimal => "List(Decimal(10, 2))",
            Self::Struct => "List(Struct(x: Int64, y: String))",
        }
    }

    /// The name of the array of it, of the width the tables measured arrays at, that they write.
    const fn array_name(self) -> &'static str {
        match self {
            Self::Int8 => "Array(Int8, 2)",
            Self::Int16 => "Array(Int16, 2)",
            Self::Int32 => "Array(Int32, 2)",
            Self::Int64 => "Array(Int64, 2)",
            Self::Int128 => "Array(Int128, 2)",
            Self::UInt8 => "Array(UInt8, 2)",
            Self::UInt16 => "Array(UInt16, 2)",
            Self::UInt32 => "Array(UInt32, 2)",
            Self::UInt64 => "Array(UInt64, 2)",
            Self::UInt128 => "Array(UInt128, 2)",
            Self::Float16 => "Array(Float16, 2)",
            Self::Float32 => "Array(Float32, 2)",
            Self::Float64 => "Array(Float64, 2)",
            Self::String => "Array(String, 2)",
            Self::Binary => "Array(Binary, 2)",
            Self::Categorical => "Array(Categorical, 2)",
            Self::Enum => "Array(Enum, 2)",
            Self::Boolean => "Array(Boolean, 2)",
            Self::Date => "Array(Date, 2)",
            Self::Time => "Array(Time, 2)",
            Self::Datetime => "Array(Datetime(us), 2)",
            Self::DatetimeZoned => "Array(Datetime(us, UTC), 2)",
            Self::Duration => "Array(Duration(us), 2)",
            Self::Null => "Array(Null, 2)",
            Self::Decimal => "Array(Decimal(10, 2), 2)",
            Self::Struct => "Array(Struct(x: Int64, y: String), 2)",
        }
    }
}

impl Representative {
    /// The dtype as the tables write it. A parameterised dtype is written as
    /// the one the tables were measured on, an array of the width they measured arrays at.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Int8 => "Int8",
            Self::Int16 => "Int16",
            Self::Int32 => "Int32",
            Self::Int64 => "Int64",
            Self::Int128 => "Int128",
            Self::UInt8 => "UInt8",
            Self::UInt16 => "UInt16",
            Self::UInt32 => "UInt32",
            Self::UInt64 => "UInt64",
            Self::UInt128 => "UInt128",
            Self::Float16 => "Float16",
            Self::Float32 => "Float32",
            Self::Float64 => "Float64",
            Self::String => "String",
            Self::Binary => "Binary",
            Self::Categorical => "Categorical",
            Self::Enum => "Enum",
            Self::Boolean => "Boolean",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::Datetime => "Datetime(us)",
            Self::DatetimeZoned => "Datetime(us, UTC)",
            Self::Duration => "Duration(us)",
            Self::Null => "Null",
            Self::Struct => "Struct(x: Int64, y: String)",
            Self::Decimal => "Decimal(10, 2)",
            Self::List(inner) => inner.list_name(),
            Self::Array(inner) => inner.array_name(),
        }
    }

    /// The representative dtype whose name is `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|dtype| dtype.name() == name)
    }

    /// The class of the dtype written `name` the way [`dtype_name`] writes it,
    /// such as `Datetime(ns)`, if it is one of the representative classes. A struct whose fields
    /// are not known is written `Struct`, and is of its class however the fields are written,
    /// even by the name of a dtype no class has. That dtype has no class of its own, and nor has
    /// a list or an array of it.
    #[must_use]
    pub fn of_name(name: &str) -> Option<Self> {
        match name {
            STRUCT_OF_UNKNOWN_FIELDS => return Some(Self::Struct),
            LIST_OF_STRUCTS_OF_UNKNOWN_FIELDS => return Some(Self::List(Inner::Struct)),
            ARRAY_OF_STRUCTS_OF_UNKNOWN_FIELDS => return Some(Self::Array(Inner::Struct)),
            _ => {}
        }
        Self::of(&read_named_dtype(name)?)
    }
}

impl fmt::Display for Representative {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

impl fmt::Display for ResultDtype {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.dtype() {
            Some(dtype) => formatter.write_str(&dtype_name(dtype)),
            None => formatter.write_str(match self.class() {
                Some(Representative::List(Inner::Struct)) => LIST_OF_STRUCTS_OF_UNKNOWN_FIELDS,
                Some(Representative::Array(Inner::Struct)) => ARRAY_OF_STRUCTS_OF_UNKNOWN_FIELDS,
                Some(class) if class != Representative::Struct => class.name(),
                _ => STRUCT_OF_UNKNOWN_FIELDS,
            }),
        }
    }
}

// How a refusal writes a class of dtypes where it holds no dtype of the class in full. This is not
// how the tables write a dtype, which is above: a class stands for every dtype it holds, so it is
// written with no parameter that a dtype of it has.

impl Inner {
    /// The name of the class of it that a refusal writes: Polars' name for the dtype, with no
    /// time unit, time zone, precision or scale that the class does not say.
    const fn class_name(self) -> &'static str {
        match self {
            Self::Datetime | Self::DatetimeZoned => "Datetime",
            Self::Duration => "Duration",
            Self::Decimal => "Decimal",
            Self::Struct => "Struct",
            scalar => scalar.class().name(),
        }
    }
}

impl Representative {
    /// The class as a refusal writes it where it holds no dtype of the class in full: Polars' name
    /// for the dtype with no time unit, time zone, precision, scale, field or width that the class
    /// does not say, such as `Datetime`, `Duration`, `Decimal`, `Struct`, `List(Datetime)` and
    /// `Array(Int64)`; the caller sets it in code font. A class that is one dtype is written as
    /// that dtype, such as `Int64`, `String` and `Date`. [`name`](Self::name) writes the one
    /// example of the class that the tables were measured on, which is the key of a line of the
    /// tables and no dtype that a case was given.
    #[must_use]
    pub fn class_name(self) -> String {
        match self {
            Self::Datetime | Self::DatetimeZoned => "Datetime".to_owned(),
            Self::Duration => "Duration".to_owned(),
            Self::Decimal => "Decimal".to_owned(),
            Self::Struct => "Struct".to_owned(),
            Self::List(inner) => format!("List({})", inner.class_name()),
            Self::Array(inner) => format!("Array({})", inner.class_name()),
            scalar => scalar.name().to_owned(),
        }
    }
}

/// How the tables write a struct whose fields are not known.
const STRUCT_OF_UNKNOWN_FIELDS: &str = "Struct";

/// How a result writes a `List` of `Struct` values whose fields are not known.
const LIST_OF_STRUCTS_OF_UNKNOWN_FIELDS: &str = "List(Struct)";

/// How a result writes an `Array` of `Struct` values whose fields are not known.
const ARRAY_OF_STRUCTS_OF_UNKNOWN_FIELDS: &str = "Array(Struct)";

/// How the tables write a dtype the walk does not know.
const UNKNOWN_DTYPE: &str = "?";

/// The dtype a field of a struct is when the walk does not know it, which the tables write `?`.
#[must_use]
pub fn unknown_dtype() -> Dtype {
    Dtype::Unclassified {
        name: UNKNOWN_DTYPE.to_owned(),
        display: UNKNOWN_DTYPE.to_owned(),
    }
}

/// The dtype a field of a struct is when the walk knows its class and not the dtype in full. It is
/// written as [`unknown_dtype`] is, `?`, and keeps the class, which [`class_of_unknown_dtype`]
/// reads back where the field is read from the dtype of its struct. Its name is the place of the
/// class in [`Representative::ALL`], so that it holds no dtype that the tables measured.
#[must_use]
pub fn unknown_dtype_of_class(class: Representative) -> Dtype {
    let place = Representative::ALL
        .iter()
        .position(|listed| *listed == class)
        .unwrap_or(Representative::ALL.len());
    Dtype::Unclassified {
        name: format!("{UNKNOWN_DTYPE}{place}"),
        display: UNKNOWN_DTYPE.to_owned(),
    }
}

/// The class that `dtype` keeps, where it is one that [`unknown_dtype_of_class`] gives.
#[must_use]
pub fn class_of_unknown_dtype(dtype: &Dtype) -> Option<Representative> {
    let Dtype::Unclassified { name, .. } = dtype else {
        return None;
    };
    let place: usize = name.strip_prefix(UNKNOWN_DTYPE)?.parse().ok()?;
    Representative::ALL.get(place).copied()
}

/// `dtype` as a rule reads it: a field of a class alone, at any depth, is of the dtype the tables
/// measured its class on, by which the rule judges the class. A message shows the dtype as it is
/// given, never this one.
pub(super) fn with_class_examples(dtype: &Dtype) -> Dtype {
    if let Some(class) = class_of_unknown_dtype(dtype) {
        return class.example_dtype();
    }
    match dtype {
        Dtype::List(inner) => Dtype::List(Box::new(with_class_examples(inner))),
        Dtype::Array(inner, width) => Dtype::Array(Box::new(with_class_examples(inner)), *width),
        Dtype::Struct(fields) => Dtype::Struct(
            fields
                .iter()
                .map(|field| Field::new(field.name(), with_class_examples(field.dtype())))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// How the tables write `dtype`: Polars' own name, with the parameters
/// spelled out and no symbol outside ASCII, such as `Datetime(us, UTC)`,
/// `Duration(ns)`, `List(Int64)` and `Array(Int64, 2)`.
#[must_use]
pub fn dtype_name(dtype: &Dtype) -> String {
    match dtype {
        Dtype::Datetime(unit, None) => format!("Datetime({})", unit.to_ascii()),
        Dtype::Datetime(unit, Some(zone)) => {
            format!("Datetime({}, {zone})", unit.to_ascii())
        }
        Dtype::Duration(unit) => format!("Duration({})", unit.to_ascii()),
        Dtype::List(inner) => format!("List({})", dtype_name(inner)),
        Dtype::Array(inner, width) => format!("Array({}, {width})", dtype_name(inner)),
        Dtype::Decimal(precision, scale) => format!("Decimal({precision}, {scale})"),
        Dtype::Struct(fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|field| {
                    format!(
                        "{}: {}",
                        field_name(field.name()),
                        dtype_name(field.dtype())
                    )
                })
                .collect();
            format!("Struct({})", fields.join(", "))
        }
        Dtype::Unclassified { .. } if class_of_unknown_dtype(dtype).is_some() => {
            UNKNOWN_DTYPE.to_owned()
        }
        Dtype::Unclassified { name, .. } => name.clone(),
        scalar => Representative::of(scalar)
            .expect("an unparameterized runtime dtype has a representative class")
            .name()
            .to_owned(),
    }
}

/// How a struct's field name is written: as it is, unless reading it back would end it too soon
/// or take it for quoted.
fn field_name(name: &str) -> String {
    if !name.contains(FIELD_END) && !name.starts_with('"') {
        return name.to_owned();
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for letter in name.chars() {
        if matches!(letter, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(letter);
    }
    quoted.push('"');
    quoted
}

/// What ends a field's name in a struct's dtype.
const FIELD_END: &str = ": ";

/// Which words a dtype's name may be made of.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Words {
    /// Those the catalogue knows: the classes' own.
    Measured,
    /// Any, where the backend names a dtype the catalogue has no class for: it is
    /// [`Dtype::Unclassified`], for the walk, and for the display, by that name.
    Named,
}

/// The dtype the tables write as `text`, as [`dtype_name`] writes it, if there is one, and the
/// walk's words are the catalogue's.
///
/// What is read is what [`dtype_name`] writes of the dtype read: a name that no such dtype is
/// written as is `None`.
fn read_dtype(text: &str) -> Option<Dtype> {
    read_dtype_of(text, Words::Measured)
}

/// The dtype that `text` is the name of, as [`dtype_name`] writes it, if there is one: any word is
/// the name of a dtype, which is [`Dtype::Unclassified`] where no class has it.
fn read_named_dtype(text: &str) -> Option<Dtype> {
    read_dtype_of(text, Words::Named)
}

fn read_dtype_of(text: &str, words: Words) -> Option<Dtype> {
    let mut reader = Reader { rest: text, words };
    let dtype = reader.dtype()?;
    (reader.rest.is_empty() && dtype_name(&dtype) == text).then_some(dtype)
}

/// What is left to read of a dtype's name.
struct Reader<'a> {
    rest: &'a str,
    words: Words,
}

impl<'a> Reader<'a> {
    /// Takes `prefix` off what is left, where what is left begins with it.
    fn eat(&mut self, prefix: &str) -> Option<()> {
        self.rest = self.rest.strip_prefix(prefix)?;
        Some(())
    }

    /// Takes the string up to, and not including, the first `end`, which must be there.
    fn up_to(&mut self, end: &str) -> Option<&'a str> {
        let at = self.rest.find(end)?;
        let (text, rest) = self.rest.split_at(at);
        self.rest = rest;
        Some(text)
    }

    /// Takes the letters and digits that begin what is left.
    fn word(&mut self) -> &'a str {
        let end = self
            .rest
            .find(|letter: char| !letter.is_ascii_alphanumeric())
            .unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    fn integer(&mut self) -> Option<usize> {
        let digits = self.word();
        // An integer is written as it is counted, with no sign and no leading zero.
        digits
            .bytes()
            .all(|digit| digit.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    }

    fn unit(&mut self) -> Option<TimeUnit> {
        TimeUnit::from_ascii(self.word())
    }

    /// Takes a field's name, as [`field_name`] writes it.
    fn field_name(&mut self) -> Option<String> {
        if self.eat("\"").is_none() {
            return self.up_to(FIELD_END).map(str::to_owned);
        }
        let mut name = String::new();
        let mut letters = self.rest.char_indices();
        while let Some((at, letter)) = letters.next() {
            match letter {
                '"' => {
                    self.rest = &self.rest[at + 1..];
                    return Some(name);
                }
                '\\' => name.push(letters.next().map(|(_, escaped)| escaped)?),
                letter => name.push(letter),
            }
        }
        None
    }

    fn dtype(&mut self) -> Option<Dtype> {
        if self.eat(UNKNOWN_DTYPE).is_some() {
            return Some(unknown_dtype());
        }
        let word = self.word();
        if self.eat("(").is_none() {
            // The classes written with no parameter are the scalar ones, and a word is one of
            // them, or the name of a dtype no class has.
            return Representative::ALL
                .into_iter()
                .find(|class| class.name() == word)
                .map(Representative::example_dtype)
                .or_else(|| {
                    (self.words == Words::Named && !word.is_empty()).then(|| Dtype::Unclassified {
                        name: word.to_owned(),
                        display: word.to_owned(),
                    })
                });
        }
        let dtype = match word {
            "Datetime" => {
                let unit = self.unit()?;
                let zone = self
                    .eat(", ")
                    .and_then(|()| self.up_to(")"))
                    .map(str::to_owned);
                Dtype::Datetime(unit, zone)
            }
            "Duration" => Dtype::Duration(self.unit()?),
            "Decimal" => {
                let precision = self.integer()?;
                self.eat(", ")?;
                Dtype::Decimal(precision, self.integer()?)
            }
            "List" => Dtype::List(Box::new(self.dtype()?)),
            "Array" => {
                let inner = self.dtype()?;
                self.eat(", ")?;
                Dtype::Array(Box::new(inner), self.integer()?)
            }
            "Struct" => {
                let mut fields = Vec::new();
                while self.eat(")").is_none() {
                    if !fields.is_empty() {
                        self.eat(", ")?;
                    }
                    let name = self.field_name()?;
                    self.eat(FIELD_END)?;
                    fields.push(Field::new(name, self.dtype()?));
                }
                return Some(Dtype::Struct(fields));
            }
            _ => return None,
        };
        self.eat(")")?;
        Some(dtype)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dageist_engine_contract::Categories;

    fn read(text: &str) -> Dtype {
        read_dtype(text).unwrap_or_else(|| panic!("{text} is a dtype the tables write"))
    }

    #[test]
    fn a_dtype_the_tables_write_is_parsed_into_its_parts() {
        assert_eq!(
            read("Datetime(ns, Europe/Berlin)"),
            Dtype::Datetime(TimeUnit::Nanoseconds, Some("Europe/Berlin".to_owned()))
        );
        assert_eq!(
            read("Datetime(ms)"),
            Dtype::Datetime(TimeUnit::Milliseconds, None)
        );
        assert_eq!(
            read("Duration(us)"),
            Dtype::Duration(TimeUnit::Microseconds)
        );
        assert_eq!(read("Decimal(38, 2)"), Dtype::Decimal(38, 2));
        assert_eq!(
            read("List(Array(Decimal(10, 2), 3))"),
            Dtype::List(Box::new(Dtype::Array(Box::new(Dtype::Decimal(10, 2)), 3)))
        );
        assert_eq!(
            read("Struct(a: Int64, b: List(String), c: ?)"),
            Dtype::Struct(vec![
                Field::new("a", Dtype::Int64),
                Field::new("b", Dtype::List(Box::new(Dtype::String))),
                Field::new("c", unknown_dtype()),
            ])
        );
        assert_eq!(read("Struct()"), Dtype::Struct(Vec::new()));
        assert_eq!(read("UInt128"), Dtype::UInt128);
    }

    #[test]
    fn a_dtype_is_read_only_as_it_is_written() {
        for text in [
            "",
            "Struct",
            "int64",
            "Object",
            "Datetime(foo)",
            "Datetime(us",
            "Datetime(us) ",
            "Decimal(010, 2)",
            "Decimal(10)",
            "Array(Int64)",
            "Array(Int64, -2)",
            "List(Int64",
            "List()",
            "Struct(a Int64)",
            "Struct(a: Int64,b: String)",
        ] {
            assert_eq!(read_dtype(text), None, "{text:?}");
        }
    }

    #[test]
    fn every_dtype_written_is_read_back_as_the_dtype() {
        for class in Representative::ALL {
            let dtype = class.example_dtype();
            assert_eq!(read_dtype(&dtype_name(&dtype)), Some(dtype), "{class:?}");
        }
        let dtype = Dtype::Struct(vec![
            Field::new(
                "zone",
                Dtype::Datetime(TimeUnit::Milliseconds, Some("Etc/GMT+3".to_owned())),
            ),
            Field::new(
                "bins",
                Dtype::Array(Box::new(Dtype::List(Box::new(Dtype::Float16))), 4),
            ),
        ]);
        assert_eq!(read_dtype(&dtype_name(&dtype)), Some(dtype));
    }

    #[test]
    fn the_class_of_a_name_is_that_of_the_dtype_it_writes() {
        assert_eq!(
            Representative::of_name("Datetime(ns)"),
            Some(Representative::Datetime)
        );
        assert_eq!(
            Representative::of_name("Datetime(ms, UTC)"),
            Some(Representative::DatetimeZoned)
        );
        assert_eq!(
            Representative::of_name("Array(Int64, 7)"),
            Some(Representative::Array(Inner::Int64))
        );
        // The view shows a struct whose fields are not all known, or not at all, as the walk
        // writes it.
        assert_eq!(
            Representative::of_name("Struct(a: ?, b: Int64)"),
            Some(Representative::Struct)
        );
        assert_eq!(
            Representative::of_name(&ResultDtype::struct_of_unknown_fields().to_string()),
            Some(Representative::Struct)
        );
        assert_eq!(Representative::of_name("?"), None);
        assert_eq!(Representative::of_name("Object"), None);
        assert_eq!(
            Representative::of_name("Categorical"),
            Some(Representative::Categorical)
        );
    }

    fn unclassified(name: &str) -> Dtype {
        Dtype::Unclassified {
            name: name.to_owned(),
            display: name.to_owned(),
        }
    }

    #[test]
    fn display_spelling_does_not_classify_unclassified_dtypes() {
        let named = unclassified("Int64");
        assert_eq!(dtype_name(&named), "Int64");
        assert_eq!(Representative::of(&named), None);

        let array = Dtype::Array(Box::new(named), 3);
        assert_eq!(dtype_name(&array), "Array(Int64, 3)");
        assert_eq!(Representative::of(&array), None);
    }

    #[test]
    fn parameterized_names_preserve_nested_types_and_field_order() {
        let dtype = Dtype::Struct(vec![
            Field::new(
                "zone",
                Dtype::Datetime(TimeUnit::Milliseconds, Some("Europe/Berlin".to_owned())),
            ),
            Field::new(
                "bins",
                Dtype::Array(
                    Box::new(Dtype::List(Box::new(Dtype::Duration(
                        TimeUnit::Nanoseconds,
                    )))),
                    4,
                ),
            ),
            Field::new("total", Dtype::Decimal(12, 4)),
        ]);
        assert_eq!(
            dtype_name(&dtype),
            "Struct(zone: Datetime(ms, Europe/Berlin), bins: Array(List(Duration(ns)), 4), total: Decimal(12, 4))",
        );
    }

    #[test]
    fn a_field_name_is_quoted_where_it_holds_what_ends_it() {
        let written = |name: &str| dtype_name(&Dtype::Struct(vec![Field::new(name, Dtype::Int64)]));
        assert_eq!(written("a"), "Struct(a: Int64)");
        assert_eq!(written("a:b"), "Struct(a:b: Int64)");
        assert_eq!(written("a, b"), "Struct(a, b: Int64)");
        assert_eq!(written("a)"), "Struct(a): Int64)");
        assert_eq!(written(""), "Struct(: Int64)");
        assert_eq!(written("a: b"), "Struct(\"a: b\": Int64)");
        assert_eq!(written("\"a"), "Struct(\"\\\"a\": Int64)");
        assert_eq!(written("x: \\"), "Struct(\"x: \\\\\": Int64)");
    }

    #[test]
    fn a_dtype_is_read_back_as_written_with_the_names_of_dtypes_that_have_no_class() {
        let read_named = |text: &str| {
            read_named_dtype(text).unwrap_or_else(|| panic!("{text} is the name of a dtype"))
        };
        for dtype in [
            unclassified("Object"),
            unclassified(UNKNOWN_DTYPE),
            Dtype::List(Box::new(unclassified("Object"))),
            Dtype::Array(Box::new(unclassified("Object")), 3),
            Dtype::Struct(vec![
                Field::new("a", unclassified("Object")),
                Field::new("b", Dtype::List(Box::new(unclassified("Object")))),
                Field::new("c", Dtype::Int64),
                Field::new("d", unknown_dtype()),
            ]),
            Dtype::Struct(vec![
                Field::new("a: b", Dtype::Int64),
                Field::new("\"c\", d: ", unclassified("Object")),
                Field::new(
                    "e",
                    Dtype::Struct(vec![Field::new("f: g", unclassified("Object"))]),
                ),
            ]),
        ] {
            let name = dtype_name(&dtype);
            assert_eq!(read_named(&name), dtype, "{name}");
            assert_eq!(dtype_name(&read_named(&name)), name);
        }
        // A word the classes have is parsed as the class, so that a name is the name of one dtype.
        assert_eq!(read_named("Int64"), Dtype::Int64);
        // A name is written one way only.
        for text in [
            "",
            "Object(",
            "Object)",
            "Struct(a: )",
            "Struct(\"a: Int64)",
            "List(Int64",
        ] {
            assert_eq!(read_named_dtype(text), None, "{text:?}");
        }
        // The tables' results are of the words the catalogue knows alone.
        assert_eq!(read_dtype("Object"), None);
        assert_eq!(read_dtype("Struct(a: Object)"), None);
        // A `Categorical` in a field, which the bins of `hist` are written as, is its class.
        let binned = read_dtype("Struct(category: Categorical, count: UInt32)");
        assert_eq!(
            binned,
            Some(Dtype::Struct(vec![
                Field::new("category", Dtype::Categorical(Categories::global())),
                Field::new("count", Dtype::UInt32),
            ]))
        );
    }

    #[test]
    fn what_an_outcome_is_written_as_is_read_back_as_the_outcome() {
        for result in [
            ResultDtype::of_class(Representative::Int64),
            ResultDtype::of_class(Representative::Struct),
            ResultDtype::of_class(Representative::Array(Inner::Duration)),
            ResultDtype::struct_of_unknown_fields(),
            ResultDtype::of_dtype(Dtype::Struct(vec![
                Field::new("a: b", Dtype::Datetime(TimeUnit::Nanoseconds, None)),
                Field::new("c", unknown_dtype()),
            ])),
        ] {
            let outcome = Outcome::Allowed(Some(Produces {
                result,
                result_length: ResultLength::Counted,
            }));
            let written = outcome.to_string();
            assert_eq!(Outcome::parse(&written).as_ref(), Ok(&outcome), "{written}");
        }
        assert!(Outcome::parse("allowed Object many").is_err());
    }

    #[test]
    fn a_struct_is_a_struct_whatever_the_dtypes_of_its_fields_are() {
        // The host writes the dtype of a column as `dtype_name` does, a field the catalogue has no
        // class for by its own name, and asks the class of what it wrote.
        for dtype in [
            Dtype::Struct(vec![Field::new("a", unclassified("BinaryOffset"))]),
            Dtype::Struct(vec![
                Field::new("a", unclassified("Object")),
                Field::new("b", Dtype::Int64),
            ]),
            Dtype::Struct(vec![Field::new(
                "a",
                Dtype::List(Box::new(unclassified("Object"))),
            )]),
            Dtype::Struct(vec![Field::new(
                "inner",
                Dtype::Struct(vec![Field::new("a", unclassified("Object"))]),
            )]),
        ] {
            let name = dtype_name(&dtype);
            assert_eq!(
                Representative::of_name(&name),
                Some(Representative::Struct),
                "{name}"
            );
        }
    }

    #[test]
    fn a_dtype_that_has_no_class_has_none_where_it_stands_alone_or_is_nested() {
        assert_eq!(Representative::of_name("List(Object)"), None);
        assert_eq!(Representative::of_name("Array(Object, 2)"), None);
        assert_eq!(Representative::of_name("Object"), None);
        assert_eq!(Representative::of_name("BinaryOffset"), None);
    }

    #[test]
    fn a_struct_whose_field_name_holds_the_separator_is_still_a_struct() {
        for field in ["a: b", "a: Int64, b", "x: ", ": y", "q\"", "\"a: b\""] {
            let dtype = Dtype::Struct(vec![
                Field::new(field, Dtype::Int64),
                Field::new("z", Dtype::String),
            ]);
            let name = dtype_name(&dtype);
            assert_eq!(
                Representative::of_name(&name),
                Some(Representative::Struct),
                "{name}"
            );
        }
    }

    #[test]
    fn a_result_is_written_as_the_tables_write_its_dtype() {
        for class in Representative::ALL {
            assert_eq!(ResultDtype::of_class(class).to_string(), class.name());
        }
        assert_eq!(
            ResultDtype::of_dtype(Dtype::Struct(vec![Field::new("a", unknown_dtype())]))
                .to_string(),
            "Struct(a: ?)"
        );
        assert_eq!(
            ResultDtype::struct_of_unknown_fields().to_string(),
            "Struct"
        );
    }
}
