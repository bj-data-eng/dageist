//! The forms of a parameter that the catalogue omits although the entry is catalogued, each with
//! the reason. [`left_out`](super::left_out::left_out) lists whole items. This list holds a way of
//! giving a parameter that Polars deprecates. The engine refuses the form where it stands, with a
//! rule whose words say what to give instead.
//!
//! The catalogue omits a form where its replacement is catalogued. The replacement gives the same
//! answers, so the editor offers each capability of the omitted form.
//! Polars deprecates each omitted form. A deprecated form can also have a bug, which Polars does
//! not fix. The deprecation and the bug are the reason.
//!
//! A test holds each form to the walk. The walk refuses a step that holds the form, with the rule
//! that the entry names. The words of the refusal give the Polars issue. List each new omitted
//! form here. Teach the test to build a step that holds it. [The catalogue
//! reference](../../../docs/reference/catalogue.md#omitted-forms) lists the forms.

/// One omitted form of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OmittedForm {
    entry: &'static str,
    parameter: &'static str,
    form: &'static str,
    deprecation: &'static str,
    issue: &'static str,
    bug: Option<&'static str>,
    rule: &'static str,
}

impl OmittedForm {
    /// The entry whose parameter takes the form, such as `Expr.is_in`.
    #[must_use]
    pub const fn entry(&self) -> &'static str {
        self.entry
    }

    /// The parameter that takes the form.
    #[must_use]
    pub const fn parameter(&self) -> &'static str {
        self.parameter
    }

    /// What the form is, in words.
    #[must_use]
    pub const fn form(&self) -> &'static str {
        self.form
    }

    /// What Polars says of the form where it deprecates it: its warning.
    #[must_use]
    pub const fn deprecation(&self) -> &'static str {
        self.deprecation
    }

    /// Where Polars deprecates the form: its issue, as `owner/repository#number`.
    #[must_use]
    pub const fn issue(&self) -> &'static str {
        self.issue
    }

    /// The bug that prompted the omission, where the form has one: what Polars does wrong with it.
    #[must_use]
    pub const fn bug(&self) -> Option<&'static str> {
        self.bug
    }

    /// The name of the rule that refuses the form, as the tables write it.
    #[must_use]
    pub const fn rule(&self) -> &'static str {
        self.rule
    }
}

/// Every omitted form, ordered by entry and parameter.
#[must_use]
pub fn omitted_forms() -> &'static [OmittedForm] {
    OMITTED
}

const OMITTED: &[OmittedForm] = &[
    OmittedForm {
        entry: "Expr.is_in",
        parameter: "other",
        form: "a collection nested as deeply as the value it follows, such as a column of its own dtype",
        deprecation: "`is_in` with a collection of the same datatype is ambiguous and deprecated. \
        Please use `implode` to return to previous behavior.",
        issue: "pola-rs/polars#22149",
        bug: Some(
            "`pl.lit(5).is_in(pl.lit(1))` panics in Polars 2.2.0. Polars makes a `Series` of the \
        unsupported dtype `Unknown(Int(1))`",
        ),
        rule: "is-in-takes-a-list",
    },
    OmittedForm {
        entry: "polars.concat",
        parameter: "strict",
        form: "`True` or `False`",
        deprecation: "the `strict` parameter for `concat` is deprecated. `how='horizontal'` already \
        requires equal heights; omit `strict`.",
        issue: "pola-rs/polars#27965",
        bug: None,
        rule: "concat-takes-no-strict",
    },
    OmittedForm {
        entry: "polars.union",
        parameter: "strict",
        form: "`True` or `False`",
        deprecation: "the `strict` parameter for `union` is deprecated. `how='horizontal'` already \
        requires equal heights; omit `strict`.",
        issue: "pola-rs/polars#27965",
        bug: None,
        rule: "concat-takes-no-strict",
    },
];
