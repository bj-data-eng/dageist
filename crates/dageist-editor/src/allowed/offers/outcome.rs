//! What the tables and the rules say of a call: whether it may stand, what it gives and how
//! it may end.

use super::super::fields::Fields;
use dageist_catalog::Entry;
use dageist_catalog::allowed::ResultDtype;
use dageist_catalog::allowed::table::ResultLength;
use dageist_engine_contract::Refusal;
use std::fmt;

/// Why whether an expression may end is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unknown {
    /// A root function takes the dtype of a column or of a literal, which its arguments decide, and
    /// the table measured it with one argument. The dtype of what it gives was not told to
    /// [`offer`](super::offer).
    TheFunctionsDtype,
    /// A dtype that is needed is not known: the argument that decides what a
    /// method gives is not chosen.
    TheResultsDtype,
    /// The fields of a struct that a method reads, drops or renames are not known, as where the
    /// expression lost them, so whether the names are fields of it is not.
    TheFieldsOfAStruct,
    /// An unnest as a join's key writes a column for each field, and how many keys the other
    /// table expands to is not known.
    AnUnnestAsAKey,
    /// An unnest of a struct that has no field expands to no expression, which Polars leaves out of
    /// what holds it or decides by its siblings.
    AnUnnestOfNoField,
    /// A numeric literal without an explicit dtype stays open in a join's key, through the calls
    /// that keep it so or as the field of a struct, and Polars does not match it with the other
    /// table's key as its dtype resolves.
    ALiteralWithoutDtypeInAKey,
    /// A field read by several names gives several columns, which are no value of one dtype outside
    /// a select or a sort.
    SeveralColumnsOfAFieldRead,
    /// An unnest that is one of several predicates of a filter expands to a predicate for each
    /// field, or to no predicate, which Polars takes as they come.
    AnUnnestAmongPredicates,
    /// Arithmetic on a struct is done field by field, and Polars does it irregularly.
    ArithmeticOnAStruct,
    /// Structs whose fields differ are combined, which Polars casts field by field and refuses or
    /// not by what the fields are.
    SupertypeOfStructsWithOtherFields,
}

impl Unknown {
    /// Every reason, in the order they are listed.
    pub const ALL: [Self; 10] = [
        Self::TheFunctionsDtype,
        Self::TheResultsDtype,
        Self::TheFieldsOfAStruct,
        Self::AnUnnestAsAKey,
        Self::AnUnnestOfNoField,
        Self::ALiteralWithoutDtypeInAKey,
        Self::SeveralColumnsOfAFieldRead,
        Self::AnUnnestAmongPredicates,
        Self::ArithmeticOnAStruct,
        Self::SupertypeOfStructsWithOtherFields,
    ];

    /// The name of the reason.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TheFunctionsDtype => "the-starts-dtype",
            Self::TheResultsDtype => "the-results-dtype",
            Self::TheFieldsOfAStruct => "the-fields-of-a-struct",
            Self::AnUnnestAsAKey => "an-unnest-as-a-key",
            Self::AnUnnestOfNoField => "an-unnest-of-no-field",
            Self::ALiteralWithoutDtypeInAKey => "a-literal-without-dtype-in-a-key",
            Self::SeveralColumnsOfAFieldRead => "several-columns-of-a-field-read",
            Self::AnUnnestAmongPredicates => "an-unnest-among-predicates",
            Self::ArithmeticOnAStruct => "arithmetic-on-a-struct",
            Self::SupertypeOfStructsWithOtherFields => "supertype-of-structs-with-other-fields",
        }
    }
}

impl fmt::Display for Unknown {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TheFunctionsDtype => "the dtype of the root of the expression is not known",
            Self::TheResultsDtype => "the dtype the arguments decide is not known",
            Self::TheFieldsOfAStruct => "the fields of the `Struct` are not known, so whether the method reads, drops or renames fields of it is not known",
            Self::AnUnnestAsAKey => "`struct.unnest` in a join key gives a key for each field, and the number of keys of the other table is not known",
            Self::AnUnnestOfNoField => "`struct.unnest` of a `Struct` with no fields gives no expression",
            Self::ALiteralWithoutDtypeInAKey => "an integer or float literal without an explicit dtype keeps a dynamic dtype, such as `dyn float`, in a join key, which does not match the dtype of the other table's key; give the literal an explicit dtype",
            Self::SeveralColumnsOfAFieldRead => "`struct.field` of several names gives several columns, which are one expression only in `select` or `sort`",
            Self::AnUnnestAmongPredicates => "`struct.unnest` among the predicates of `filter` gives a predicate for each field, or no predicate",
            Self::ArithmeticOnAStruct => "arithmetic on a `Struct` is applied field by field, so its dtype depends on the dtype of each field",
            Self::SupertypeOfStructsWithOtherFields => "`Struct`s with different fields are cast field by field to a supertype, which depends on the dtype of each field",
        })
    }
}

/// Whether an expression may end after an entry, in the context it stands in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// It may.
    Allowed,
    /// It may not, for this reason.
    Refused(Refusal),
    /// What the tables and the rules hold does not say.
    NotKnown(Unknown),
}

impl Ending {
    /// Whether it may end there.
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed)
    }

    /// The refusal, when it may not.
    #[must_use]
    pub const fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            _ => None,
        }
    }
}

/// What an entry that may stand at an `InsertionPoint` gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allowance {
    pub(super) result: Option<ResultDtype>,
    pub(super) result_length: ResultLength,
    pub(super) ending: Ending,
    pub(super) fields: Option<Fields>,
    pub(super) columns: Option<Fields>,
    pub(super) width: Option<usize>,
}

impl Allowance {
    /// What the element of the body of a list is: `result` for each element, which is one value
    /// per row of the elements. No table is asked of it, for the element stands in no context
    /// that the tables are measured in.
    pub(crate) const fn of_an_element(result: Option<ResultDtype>) -> Self {
        Self {
            result,
            result_length: ResultLength::FrameLength,
            ending: Ending::Allowed,
            fields: None,
            columns: None,
            width: None,
        }
    }

    /// The same allowance that gives a scalar, as a column does in the body of a list, where it is
    /// the value of the row.
    #[must_use]
    pub(crate) const fn of_a_scalar(mut self) -> Self {
        self.result_length = ResultLength::Scalar;
        self
    }

    /// The same allowance with no dtype for the result, where the argument that
    /// was judged adapts to what it follows and the tables, measured with typed
    /// columns, cannot say what the call gives.
    pub(in crate::allowed) fn without_result(mut self) -> Self {
        self.result = None;
        self
    }

    /// The same allowance with the dtype and result length that a call gives for every dtype of a
    /// numeric literal argument.
    /// [`same_for_any_literal_without_dtype`](super::literals_without_dtype::same_for_any_literal_without_dtype)
    /// finds them.
    pub(in crate::allowed) fn with_result(
        mut self,
        result: ResultDtype,
        result_length: ResultLength,
    ) -> Self {
        self.result = Some(result);
        self.result_length = result_length;
        self
    }

    /// The same allowance whose result is an array of `width`, or is no array where `width` is
    /// `None`, and holds no fields of a struct: a call that gives the values another shape.
    #[must_use]
    pub(crate) fn reshaped(mut self, width: Option<usize>, keeps_the_fields: bool) -> Self {
        self.width = width;
        if !keeps_the_fields {
            self.fields = None;
        }
        self
    }

    /// The same allowance whose result is `result`, with the result length it had. This is for a
    /// dtype of which the walk knows more than the table, or less. The table measured a class on
    /// one dtype of it.
    #[must_use]
    pub(crate) fn with_result_dtype(mut self, result: ResultDtype) -> Self {
        self.result = Some(result);
        self
    }

    /// The same allowance with `ending` as whether the expression may end after the entry,
    /// where another context than the entry's own is the one the expression ends in.
    pub(in crate::allowed) fn ending_as(mut self, ending: Ending) -> Self {
        self.ending = ending;
        self
    }

    /// The dtype the expression has after the entry. `None` where it is not
    /// known from the entry: a root function takes the
    /// dtype of a column or of a group, and a method that takes an argument
    /// gives a dtype the argument decides.
    #[must_use]
    pub const fn result(&self) -> Option<&ResultDtype> {
        self.result.as_ref()
    }

    /// The fields of the struct the expression has after the entry, where it is one whose fields
    /// are known: the struct a call makes, the one it keeps, or the one a field read holds.
    #[must_use]
    pub const fn fields(&self) -> Option<&Fields> {
        self.fields.as_ref()
    }

    /// The width of the `Array` the expression has after the entry where the entry decides it: the
    /// `Array` a field read holds.
    #[must_use]
    pub const fn width(&self) -> Option<usize> {
        self.width
    }

    /// The columns the entry writes where it writes several, one for each field of a struct it
    /// unnests, and the fields are known. The expression has no single dtype then.
    #[must_use]
    pub const fn columns(&self) -> Option<&Fields> {
        self.columns.as_ref()
    }

    /// The result length of the expression after the entry.
    #[must_use]
    pub const fn result_length(&self) -> ResultLength {
        self.result_length
    }

    /// Whether the expression may end after the entry, in the context it
    /// stands in. An expression that is only to be continued is fine, and an
    /// entry that cannot end it may be followed by one that can: an entry that
    /// may not end an expression may still stand.
    ///
    /// A refusal is the rule that the expression, ended here, would break, or
    /// else the reason Polars refused the entry ending an expression in this
    /// context, as the table of contexts recorded it.
    #[must_use]
    pub const fn can_end(&self) -> &Ending {
        &self.ending
    }
}

/// Whether an entry may stand at an `InsertionPoint`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It may, and gives this.
    Allowed(Allowance),
    /// It may not, for this reason.
    Refused(Refusal),
}

impl Verdict {
    /// The allowance, when the entry may stand there.
    #[must_use]
    pub const fn allowance(&self) -> Option<&Allowance> {
        match self {
            Self::Allowed(allowance) => Some(allowance),
            Self::Refused(_) => None,
        }
    }

    /// The refusal, when it may not.
    #[must_use]
    pub const fn refusal(&self) -> Option<&Refusal> {
        match self {
            Self::Allowed(_) => None,
            Self::Refused(refusal) => Some(refusal),
        }
    }

    /// Whether the entry may stand there.
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed(_))
    }
}

/// An entry and whether it may stand at an `InsertionPoint`.
#[derive(Debug, Clone)]
pub struct Offer {
    pub(super) entry: &'static Entry,
    pub(super) verdict: Verdict,
}

impl Offer {
    /// The entry.
    #[must_use]
    pub const fn entry(&self) -> &'static Entry {
        self.entry
    }

    /// Whether it may stand there, or why not.
    #[must_use]
    pub const fn verdict(&self) -> &Verdict {
        &self.verdict
    }
}
