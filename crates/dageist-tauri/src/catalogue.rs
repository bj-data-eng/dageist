//! The catalogue of operations, as the view receives it.
//!
//! The engine's catalogue describes every Polars operation the step editor can
//! offer, and its language file gives the words shown for them. The view draws
//! each parameter by the rule for its kind, so this module translates both
//! into one serializable value. It mirrors `CatalogueView` in
//! `ui/packages/host/src/contract.ts`.
//!
//! The view's decoder tests and the bridge's tests read
//! `ui/packages/host/fixtures/catalogue.json`, a snapshot of exactly what the
//! command returns. A test keeps the two equal.

use std::fmt;

use dageist_catalog::allowed::{ContextPosition, Nested, Outer};
use dageist_catalog::{
    Applies, Comparison, DefaultValue, Entry, EntryKind, Family, Kind, Laziness, Parameter,
    ParameterDefault, Shape, ValueType, entries,
};
use dageist_editor::allowed::Literal;
use dageist_editor::catalog::{Setting, Words, english};
use dageist_engine_contract::DocumentDtype;
use serde::Serialize;

use crate::dtype::DtypeView;
use crate::failure::ErrorView;

/// How many of its kind a parameter holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "shape", rename_all = "camelCase")]
enum ShapeView {
    One,
    Many,
    /// One, or one for each item of the parameter `of`.
    PerItem {
        of: &'static str,
    },
}

/// The type of a literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum ValueTypeView {
    Integer,
    Float,
    String,
    Date,
    Any,
    AnyOrList,
}

/// One word of a choice: as Polars spells it, and as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ChoiceView {
    word: &'static str,
    shown: String,
}

/// The word for `None` and what it does, as the language file gives them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct NoneView {
    shown: String,
    hint: String,
}

/// What a parameter holds, which decides how the view draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ParameterKindView {
    Expression,
    Column,
    /// The name of a field of a struct.
    Field,
    Value {
        #[serde(rename = "type")]
        value_type: ValueTypeView,
    },
    Boolean,
    Choice {
        words: Vec<ChoiceView>,
    },
    Dtype,
    Duration,
    /// A regular expression. Where the entry has a Boolean parameter that makes the pattern a
    /// literal string, as `literal` does, that parameter's name.
    Pattern {
        #[serde(rename = "literalParameter")]
        literal_parameter: Option<&'static str>,
    },
    /// A time zone, as Polars reads one. A parameter that may also be given `None`, as
    /// `replace_time_zone`'s is, says so.
    TimeZone {
        none: Option<NoneView>,
    },
    Table,
    Path,
    Pairs {
        key: Box<ParameterKindView>,
        value: Box<ParameterKindView>,
        /// The kind of the one argument that may stand for every entry, where the parameter also
        /// takes one: `cast`'s `dtypes` takes one dtype for every column.
        #[serde(rename = "orOne")]
        or_one: Option<Box<ParameterKindView>>,
    },
}

/// What a parameter holds when it is not given, as the engine reads Polars'
/// default.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum DefaultView {
    /// It must be given.
    Required,
    /// Python's `None`: unset, which leaves the choice to Polars.
    PythonNone,
    Boolean {
        value: bool,
    },
    Integer {
        value: i64,
    },
    Float {
        value: f64,
    },
    String {
        value: String,
    },
    /// A tuple of Booleans.
    Booleans {
        values: Vec<bool>,
    },
    /// An empty `*` or `**` parameter.
    Empty,
    /// A default the engine does not parse as a value.
    Other,
}

/// What a parameter holds, in the one shape the view draws every kind of
/// parameter from. It mirrors `SettingView` in `ui/packages/host/src/contract.ts`. An integer,
/// a float or a string comes with the words the engine shows it as.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum SettingView {
    /// Still to be given. The view's own word for it is `unset`.
    #[serde(rename = "unset")]
    ToGive,
    Boolean {
        value: bool,
    },
    Integer {
        value: i64,
        shown: String,
    },
    Float {
        value: f64,
        shown: String,
    },
    /// A value given as a string: a string, a duration or a path.
    String {
        value: String,
        shown: String,
    },
    /// A name picked from a list: a choice's word, a dtype, a column or a table.
    Word {
        value: String,
    },
    /// An expression that reads this column.
    Column {
        column: String,
    },
    /// An expression whose root is `polars.element`, followed by this method.
    Element {
        method: &'static str,
    },
    /// A comparison of a column with something else, by the entry that compares.
    Comparison {
        entry: &'static str,
        column: Box<SettingView>,
        other: Box<SettingView>,
    },
    List {
        items: Vec<SettingView>,
    },
    Pairs {
        entries: Vec<PairView>,
    },
}

/// One entry of pairs.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct PairView {
    key: SettingView,
    value: SettingView,
}

/// The view of a setting the engine gives.
pub(crate) fn setting_view(setting: &Setting) -> SettingView {
    match setting {
        Setting::ToGive => SettingView::ToGive,
        Setting::Boolean(value) => SettingView::Boolean { value: *value },
        Setting::Integer(value) => SettingView::Integer {
            value: *value,
            shown: Literal::Integer(*value).shown(),
        },
        Setting::Float(value) => SettingView::Float {
            value: *value,
            shown: Literal::Float(*value).shown(),
        },
        Setting::String(value) => SettingView::String {
            value: value.clone(),
            shown: Literal::String(value.clone()).shown(),
        },
        Setting::Word(value) => SettingView::Word {
            value: value.clone(),
        },
        Setting::Column(column) => SettingView::Column {
            column: column.clone(),
        },
        Setting::Element(method) => SettingView::Element { method },
        Setting::Comparison {
            entry,
            column,
            other,
        } => SettingView::Comparison {
            entry,
            column: Box::new(setting_view(column)),
            other: Box::new(setting_view(other)),
        },
        Setting::List(items) => SettingView::List {
            items: items.iter().map(setting_view).collect(),
        },
        Setting::Pairs(entries) => SettingView::Pairs {
            entries: entries
                .iter()
                .map(|(key, value)| PairView {
                    key: setting_view(key),
                    value: setting_view(value),
                })
                .collect(),
        },
    }
}

/// A position that holds an expression, as the engine's tables name it: of a
/// step, or inside an expression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ContextPositionView {
    /// A position of a step.
    Outer { name: &'static str },
    /// A position inside an expression.
    Nested { name: &'static str },
}

const fn context_position_view(context_position: ContextPosition) -> ContextPositionView {
    match context_position {
        ContextPosition::Outer(outer) => ContextPositionView::Outer {
            name: Outer::name(outer),
        },
        ContextPosition::Nested(nested) => ContextPositionView::Nested {
            name: Nested::name(nested),
        },
    }
}

/// One parameter of an entry.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct ParameterView {
    /// Python's name, which identifies the parameter.
    name: &'static str,
    /// The name shown for it.
    shown: String,
    /// The hint the language file gives it, shown beside its name as a note.
    hint: String,
    kind: ParameterKindView,
    shape: ShapeView,
    /// Polars' default, read by the engine.
    default: DefaultView,
    /// What the parameter holds when it is not given, as a setting, or `None`
    /// where it must be given, Polars decides or the default is not a value.
    default_setting: Option<SettingView>,
    /// The context of the expression the parameter holds, when a named position
    /// holds it. The tables of allowed combinations are asked at that position.
    context_position: Option<ContextPositionView>,
    /// The table parameter of the same entry whose columns the parameter is picked from, or
    /// `None` where it is picked from the columns the step is given.
    columns_of: Option<&'static str>,
    /// Whether Python takes the parameter only by its name. A starred or double-starred parameter
    /// is not one.
    keyword_only: bool,
    /// Whether the editor offers the parameter: it lists it among a method's options. One that is
    /// not is in Python's signature and changes nothing here.
    offered: bool,
}

/// What an entry is applied to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum AppliesView {
    Expression,
    Frame,
    /// A call on a group by, after the call that groups: `having`, or one that finishes the
    /// grouping.
    Grouped,
    Function,
    /// One call of a `when`, `then` and `otherwise` expression.
    Condition,
}

/// What an entry is on a group by: the call that begins a step that groups, or one on the group
/// by, the predicate of the groups it keeps or the call that finishes the grouping and gives the
/// table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum GroupedView {
    Begins,
    Having,
    Finishes,
}

/// One operation of the catalogue.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct EntryView {
    id: &'static str,
    applies: AppliesView,
    /// What the entry is on a group by, `null` for an entry that is not of one.
    grouped: Option<GroupedView>,
    family: &'static str,
    name: String,
    hint: String,
    head: Option<String>,
    lazy: bool,
    parameters: Vec<ParameterView>,
}

/// A family or a dtype group: its key and the words shown for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct WordsView {
    key: &'static str,
    title: String,
}

/// A comparison of a column with a value: the entry that makes it, and its sign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct ComparisonView {
    entry: &'static str,
    sign: String,
}

/// The whole catalogue with its words.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogueView {
    families: Vec<WordsView>,
    /// The dtypes a document can name, in the order a list gives them, each as a list sets it when
    /// it is picked.
    listed_dtypes: Vec<DtypeView>,
    /// The comparisons a test makes, in the order they are offered, each by the entry that makes
    /// it and the sign the language file gives it.
    comparisons: Vec<ComparisonView>,
    entries: Vec<EntryView>,
}

/// A word the catalogue needs that the language file does not give.
///
/// The English file is part of the program and the engine's tests prove it
/// gives every word, so this does not happen in a built program. The view is
/// still built to answer with it, not to panic or to show a made-up word: a
/// command that fails tells the view what is missing, and a language file
/// loaded from outside would meet the same rule.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MissingWord(String);

impl fmt::Display for MissingWord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "the language file gives no {}", self.0)
    }
}

impl From<MissingWord> for ErrorView {
    fn from(error: MissingWord) -> Self {
        Self::new(error.to_string())
    }
}

/// The word the language file gave, or what is missing.
fn given(word: Option<&str>, what: impl FnOnce() -> String) -> Result<String, MissingWord> {
    word.map(str::to_owned).ok_or_else(|| MissingWord(what()))
}

/// What the view reads of where an entry applies, and `None` for a reader or a writer entry, which
/// the view leaves out until the step editor draws the start and the writer of a query.
const fn applies_view(applies: Applies) -> Option<AppliesView> {
    match applies {
        Applies::Expression => Some(AppliesView::Expression),
        Applies::Frame => Some(AppliesView::Frame),
        Applies::Grouped => Some(AppliesView::Grouped),
        Applies::Function => Some(AppliesView::Function),
        Applies::Condition => Some(AppliesView::Condition),
        Applies::Reader | Applies::Writer => None,
    }
}

fn default_view(default: ParameterDefault) -> DefaultView {
    match default.value() {
        DefaultValue::Required => DefaultView::Required,
        DefaultValue::Unset => DefaultView::PythonNone,
        DefaultValue::Boolean(value) => DefaultView::Boolean { value },
        DefaultValue::Integer(value) => DefaultView::Integer { value },
        DefaultValue::Float(value) => DefaultView::Float { value },
        DefaultValue::String(value) => DefaultView::String { value },
        DefaultValue::Booleans(values) => DefaultView::Booleans { values },
        DefaultValue::Empty => DefaultView::Empty,
        DefaultValue::Other => DefaultView::Other,
    }
}

const fn value_type_view(value_type: ValueType) -> ValueTypeView {
    match value_type {
        ValueType::Integer => ValueTypeView::Integer,
        ValueType::Float => ValueTypeView::Float,
        ValueType::String => ValueTypeView::String,
        ValueType::Date => ValueTypeView::Date,
        ValueType::Any => ValueTypeView::Any,
        ValueType::AnyOrList => ValueTypeView::AnyOrList,
    }
}

fn shape_view(shape: Shape) -> ShapeView {
    match shape {
        Shape::One => ShapeView::One,
        Shape::Many => ShapeView::Many,
        Shape::PerItem(of) => ShapeView::PerItem { of },
    }
}

fn kind_view(
    entry: &Entry,
    parameter: &Parameter,
    words: &Words,
) -> Result<ParameterKindView, MissingWord> {
    kind_of(entry, parameter, parameter.kind(), words)
}

fn kind_of(
    entry: &Entry,
    parameter: &Parameter,
    kind: Kind,
    words: &Words,
) -> Result<ParameterKindView, MissingWord> {
    Ok(match kind {
        Kind::Expression(_) => ParameterKindView::Expression,
        Kind::Column => ParameterKindView::Column,
        Kind::Field => ParameterKindView::Field,
        Kind::Value(value_type) => ParameterKindView::Value {
            value_type: value_type_view(value_type),
        },
        Kind::Boolean => ParameterKindView::Boolean,
        Kind::Choice(choices) => ParameterKindView::Choice {
            words: choices
                .iter()
                .map(|&word| {
                    Ok(ChoiceView {
                        word,
                        shown: given(
                            words.choice_word(entry.id(), parameter.name(), word),
                            || {
                                format!(
                                    "word for {word} of {}#{}",
                                    entry.id().as_str(),
                                    parameter.name()
                                )
                            },
                        )?,
                    })
                })
                .collect::<Result<_, MissingWord>>()?,
        },
        Kind::Dtype => ParameterKindView::Dtype,
        Kind::Duration => ParameterKindView::Duration,
        Kind::Pattern => ParameterKindView::Pattern {
            literal_parameter: parameter.literal_parameter(),
        },
        Kind::TimeZone => ParameterKindView::TimeZone {
            none: if parameter.takes_no_time_zone() {
                let missing = || {
                    MissingWord(format!(
                        "word for none of {}#{}",
                        entry.id().as_str(),
                        parameter.name()
                    ))
                };
                let (shown, hint) = words
                    .parameter_none(entry.id(), parameter.name())
                    .ok_or_else(missing)?;
                let (shown, hint) = (shown.to_owned(), hint.to_owned());
                Some(NoneView { shown, hint })
            } else {
                None
            },
        },
        Kind::Table => ParameterKindView::Table,
        Kind::Path => ParameterKindView::Path,
        Kind::Held(_) => unreachable!("`entry_view` leaves out a held parameter"),
        // Pairs of a column and a dtype, or one dtype for every column, which the view draws as a
        // form of its own.
        Kind::ColumnDtypes => ParameterKindView::Pairs {
            key: Box::new(kind_of(entry, parameter, Kind::Column, words)?),
            value: Box::new(kind_of(entry, parameter, Kind::Dtype, words)?),
            or_one: Some(Box::new(kind_of(entry, parameter, Kind::Dtype, words)?)),
        },
        Kind::Pairs(key, value) => ParameterKindView::Pairs {
            key: Box::new(kind_of(entry, parameter, *key, words)?),
            value: Box::new(kind_of(entry, parameter, *value, words)?),
            or_one: None,
        },
    })
}

fn parameter_view(
    entry: &Entry,
    parameter: &Parameter,
    words: &Words,
) -> Result<ParameterView, MissingWord> {
    let id = entry.id();
    let at = || format!("{}#{}", id.as_str(), parameter.name());
    Ok(ParameterView {
        name: parameter.name(),
        shown: given(words.parameter_name(id, parameter.name()), || {
            format!("name of {}", at())
        })?,
        hint: given(words.parameter_hint(id, parameter.name()), || {
            format!("hint of {}", at())
        })?,
        kind: kind_view(entry, parameter, words)?,
        shape: shape_view(parameter.shape()),
        default: default_view(parameter.default()),
        default_setting: dageist_editor::catalog::default_setting(parameter)
            .as_ref()
            .map(setting_view),
        context_position: ContextPosition::of_parameter(id.as_str(), parameter.name())
            .map(context_position_view),
        columns_of: parameter.columns_of(),
        keyword_only: parameter.is_keyword_only(),
        offered: parameter.offered(),
    })
}

fn entry_view(
    entry: &Entry,
    applies: AppliesView,
    words: &Words,
) -> Result<EntryView, MissingWord> {
    let id = entry.id();
    Ok(EntryView {
        id: id.as_str(),
        applies,
        grouped: match entry.kind() {
            EntryKind::Grouping => Some(GroupedView::Begins),
            EntryKind::GroupedStep => Some(GroupedView::Having),
            EntryKind::GroupedEnd => Some(GroupedView::Finishes),
            _ => None,
        },
        family: entry.family().key(),
        name: given(words.entry_name(id), || format!("name of {}", id.as_str()))?,
        hint: given(words.entry_hint(id), || format!("hint of {}", id.as_str()))?,
        // Only the steps of a table's list have a head, so its absence is not a gap.
        head: words.entry_head(id).map(str::to_owned),
        lazy: entry.laziness() == Laziness::Lazy,
        parameters: entry
            .parameters()
            .iter()
            .filter(|parameter| !matches!(parameter.kind(), Kind::Held(_)))
            .map(|parameter| parameter_view(entry, parameter, words))
            .collect::<Result<_, _>>()?,
    })
}

/// Builds the view of the catalogue with the words of `words`.
fn catalogue_view(words: &Words) -> Result<CatalogueView, MissingWord> {
    let shown: Vec<(&Entry, AppliesView)> = entries()
        .iter()
        .filter_map(|entry| Some((entry, applies_view(entry.applies())?)))
        .collect();
    Ok(CatalogueView {
        // A family of no entry that the view holds is left out with them.
        families: Family::ALL
            .iter()
            .filter(|&&family| shown.iter().any(|(entry, _)| entry.family() == family))
            .map(|&family| {
                Ok(WordsView {
                    key: family.key(),
                    title: given(words.family_title(family), || {
                        format!("title of the family {}", family.key())
                    })?,
                })
            })
            .collect::<Result<_, MissingWord>>()?,
        listed_dtypes: DocumentDtype::listed()
            .iter()
            .map(DtypeView::from)
            .collect(),
        comparisons: Comparison::ALL
            .iter()
            .map(|&comparison| {
                Ok(ComparisonView {
                    entry: comparison.entry(),
                    sign: given(words.sign(comparison), || {
                        format!("sign of {}", comparison.entry())
                    })?,
                })
            })
            .collect::<Result<_, MissingWord>>()?,
        entries: shown
            .into_iter()
            .map(|(entry, applies)| entry_view(entry, applies, words))
            .collect::<Result<_, _>>()?,
    })
}

/// The catalogue of operations with its English words.
pub fn english_catalogue() -> Result<CatalogueView, ErrorView> {
    Ok(catalogue_view(english())?)
}

/// Reports the catalogue of operations, with its English words, to the view.
#[tauri::command]
pub fn operation_catalogue() -> Result<CatalogueView, ErrorView> {
    english_catalogue()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn view() -> Value {
        serde_json::to_value(operation_catalogue().expect("the catalogue builds"))
            .expect("the catalogue serializes")
    }

    fn entry(view: &Value, id: &str) -> Value {
        view["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|entry| entry["id"] == id)
            .unwrap_or_else(|| panic!("no entry {id}"))
            .clone()
    }

    fn parameter(view: &Value, id: &str, name: &str) -> Value {
        entry(view, id)["parameters"]
            .as_array()
            .expect("parameters")
            .iter()
            .find(|parameter| parameter["name"] == name)
            .unwrap_or_else(|| panic!("no parameter {name} of {id}"))
            .clone()
    }

    #[test]
    fn a_time_zone_that_may_be_none_carries_the_words_for_none_from_the_language_file() {
        let view = view();
        // Python's `replace_time_zone` takes `None` to take the zone off, and the editor shows the
        // word and its hint as the language file gives them; `convert_time_zone` takes a zone only.
        assert_eq!(
            parameter(&view, "Expr.dt.replace_time_zone", "time_zone")["kind"],
            json!({
                "kind": "timeZone",
                "none": { "shown": "None", "hint": "naive Datetime, with the time zone unset" }
            })
        );
        assert_eq!(
            parameter(&view, "Expr.dt.convert_time_zone", "time_zone")["kind"],
            json!({ "kind": "timeZone", "none": null })
        );
    }

    #[test]
    fn a_parameter_that_does_nothing_for_the_editor_is_not_offered_and_the_others_are() {
        let view = view();
        // A pattern literal is always refused when it is not a valid regular expression, so
        // `strict` changes nothing for `contains` and `find`, which the editor does not list. For
        // a split it decides what a separator that is a column of patterns does, so it stays.
        for id in ["Expr.str.contains", "Expr.str.find"] {
            assert_eq!(
                parameter(&view, id, "strict")["offered"],
                json!(false),
                "{id}"
            );
            assert_eq!(
                parameter(&view, id, "literal")["offered"],
                json!(true),
                "{id}"
            );
        }
        assert_eq!(
            parameter(&view, "Expr.str.split", "strict")["offered"],
            json!(true)
        );
        assert_eq!(parameter(&view, "Expr.shift", "n")["offered"], json!(true));
    }

    #[test]
    fn shift_serializes_as_its_python_signature_and_the_catalogue_rules_give() {
        // `Expr.shift(n=1, *, fill_value=None)`: `n` is an integer or an
        // expression, `fill_value` any expression, both one value and lazy-safe.
        // The words are those of the English file.
        assert_eq!(
            entry(&view(), "Expr.shift"),
            json!({
                "id": "Expr.shift",
                "applies": "expression",
                "grouped": null,
                "family": "rows",
                "name": "shift",
                "hint": "values shifted by n indices",
                "head": null,
                "lazy": true,
                "parameters": [
                    {
                        "name": "n",
                        "shown": "n",
                        "hint": "number of indices to shift forward; negative shifts the other way",
                        "kind": { "kind": "expression" },
                        "shape": { "shape": "one" },
                        "default": { "kind": "integer", "value": 1 },
                        "defaultSetting": { "kind": "integer", "value": 1, "shown": "1" },
                        "contextPosition": null,
                        "columnsOf": null,
                        "keywordOnly": false,
                        "offered": true
                    },
                    {
                        "name": "fill_value",
                        "shown": "fill_value",
                        "hint": "value to fill the resulting nulls with",
                        "kind": { "kind": "expression" },
                        "shape": { "shape": "one" },
                        "default": { "kind": "pythonNone" },
                        "defaultSetting": null,
                        "contextPosition": null,
                        "columnsOf": null,
                        "keywordOnly": true,
                        "offered": true
                    }
                ]
            })
        );
    }

    #[test]
    fn a_choice_parameter_serializes_each_word_with_its_shown_word() {
        // `LazyFrame.join(..., how='inner')`, with `how` one of Polars' seven
        // join strategies.
        let words = ["inner", "left", "right", "full", "semi", "anti", "cross"]
            .map(|word| json!({ "word": word, "shown": word }));
        assert_eq!(
            parameter(&view(), "LazyFrame.join", "how"),
            json!({
                "name": "how",
                "shown": "how",
                "hint": "join strategy",
                "kind": { "kind": "choice", "words": words },
                "shape": { "shape": "one" },
                "default": { "kind": "string", "value": "inner" },
                "defaultSetting": { "kind": "word", "value": "inner" },
                "contextPosition": null,
                "columnsOf": null,
                "keywordOnly": false,
                "offered": true
            })
        );
    }

    #[test]
    fn a_per_item_parameter_names_the_parameter_it_follows() {
        // `LazyFrame.sort(by, *more_by, descending=False, ...)`: one Boolean, or
        // one for each of `by`.
        assert_eq!(
            parameter(&view(), "LazyFrame.sort", "descending"),
            json!({
                "name": "descending",
                "shown": "descending",
                "hint": "sort in descending order",
                "kind": { "kind": "boolean" },
                "shape": { "shape": "perItem", "of": "by" },
                "default": { "kind": "boolean", "value": false },
                "defaultSetting": { "kind": "boolean", "value": false },
                "contextPosition": null,
                "columnsOf": null,
                "keywordOnly": true,
                "offered": true
            })
        );
    }

    #[test]
    fn the_comparisons_a_test_makes_come_with_the_signs_of_the_language_file() {
        // Each is an entry of the catalogue that takes what a column is compared with as `other`,
        // in the order they are offered. The signs are written as on paper: `≠`, `≥` and `≤`
        // each take one character, while Polars' own operators keep `!=`, `>=` and `<=`.
        let view = view();
        assert_eq!(
            view["comparisons"],
            json!([
                { "entry": "Expr.eq", "sign": "==" },
                { "entry": "Expr.ne", "sign": "≠" },
                { "entry": "Expr.gt", "sign": ">" },
                { "entry": "Expr.ge", "sign": "≥" },
                { "entry": "Expr.lt", "sign": "<" },
                { "entry": "Expr.le", "sign": "≤" },
            ])
        );
        for comparison in view["comparisons"].as_array().expect("comparisons") {
            let id = comparison["entry"].as_str().expect("an entry");
            assert_eq!(
                parameter(&view, id, "other")["kind"],
                json!({ "kind": "expression" }),
                "{id}"
            );
        }
    }

    #[test]
    fn a_required_parameter_has_a_required_default_and_a_step_has_a_head() {
        let view = view();
        // `LazyFrame.join(other, ...)`: `other` has no default.
        let other = parameter(&view, "LazyFrame.join", "other");
        assert_eq!(other["default"], json!({ "kind": "required" }));
        assert_eq!(other["kind"], json!({ "kind": "table" }));
        // A frame step is the only entry with a plain head.
        assert!(entry(&view, "LazyFrame.join")["head"].is_string());
        assert_eq!(entry(&view, "LazyFrame.join")["applies"], "frame");
        assert_eq!(entry(&view, "polars.col")["applies"], "function");
    }

    #[test]
    fn a_call_on_a_group_by_says_whether_it_keeps_groups_or_finishes_the_grouping() {
        let view = view();
        assert_eq!(entry(&view, "LazyGroupBy.having")["grouped"], "having");
        for finishing in [
            "LazyGroupBy.agg",
            "LazyGroupBy.len",
            "LazyGroupBy.sum",
            "LazyGroupBy.quantile",
            "LazyGroupBy.head",
            "LazyGroupBy.tail",
        ] {
            assert_eq!(
                entry(&view, finishing)["grouped"],
                "finishes",
                "{finishing}"
            );
        }
        for beginning in [
            "LazyFrame.group_by",
            "LazyFrame.rolling",
            "LazyFrame.group_by_dynamic",
        ] {
            assert_eq!(entry(&view, beginning)["grouped"], "begins", "{beginning}");
        }
        // Only a call that begins a grouping or a call on a group by is any of them, and each
        // says so: the calls that apply to a group by are those that keep groups or finish it.
        for entry in view["entries"].as_array().expect("entries") {
            let on_a_group_by = matches!(entry["grouped"].as_str(), Some("having" | "finishes"));
            assert_eq!(
                on_a_group_by,
                entry["applies"] == "grouped",
                "{}",
                entry["id"]
            );
        }
    }

    #[test]
    fn defaults_serialize_as_the_value_the_engine_read() {
        let view = view();
        // Each case: entry, parameter, and the value the engine read from Polars' default.
        // `LazyFrame.join(..., coalesce=None, allow_parallel=True)`, `filter(*predicates)`,
        // `filter(**constraints)`, and `LazyFrame.pivot(separator='_')`.
        let cases = [
            (
                "LazyFrame.join",
                "coalesce",
                json!({ "kind": "pythonNone" }),
            ),
            (
                "LazyFrame.join",
                "allow_parallel",
                json!({ "kind": "boolean", "value": true }),
            ),
            ("LazyFrame.filter", "predicates", json!({ "kind": "empty" })),
            (
                "LazyFrame.filter",
                "constraints",
                json!({ "kind": "empty" }),
            ),
            (
                "LazyFrame.pivot",
                "separator",
                json!({ "kind": "string", "value": "_" }),
            ),
        ];
        for (id, name, read) in cases {
            let found = parameter(&view, id, name);
            assert_eq!(found["default"], read, "{id} {name}");
        }
    }

    #[test]
    fn a_default_is_parsed_as_each_type_python_writes() {
        // The kinds that no catalogued parameter has yet, from Python's own spellings.
        let cases = [
            ("7", json!({ "kind": "integer", "value": 7 })),
            ("-2", json!({ "kind": "integer", "value": -2 })),
            ("0.5", json!({ "kind": "float", "value": 0.5 })),
            ("'x'", json!({ "kind": "string", "value": "x" })),
            ("DEFAULT_QUERY_OPT_FLAGS", json!({ "kind": "other" })),
        ];
        for (python, read) in cases {
            let python: &'static str = python;
            let value = serde_json::to_value(default_view(ParameterDefault::Python(python)))
                .expect("a default serializes");
            assert_eq!(value, read, "{python}");
        }
        assert_eq!(
            serde_json::to_value(default_view(ParameterDefault::Required))
                .expect("a default serializes"),
            json!({ "kind": "required" })
        );
    }

    #[test]
    fn the_calls_of_a_condition_apply_to_a_condition() {
        let view = view();
        // `polars.when(*predicates, **constraints)` is the root of one, `Then.otherwise(statement)`
        // ends it, and both are of the condition family.
        let when = entry(&view, "polars.when");
        assert_eq!(when["applies"], "condition");
        assert_eq!(when["family"], "condition");
        assert_eq!(when["head"], Value::Null);
        let statement = parameter(&view, "Then.otherwise", "statement");
        assert_eq!(statement["default"], json!({ "kind": "required" }));
        assert_eq!(statement["kind"], json!({ "kind": "expression" }));
        assert_eq!(entry(&view, "Then.otherwise")["applies"], "condition");
        // `polars.element()` is a function of the `functions` family, with no parameter.
        let element = entry(&view, "polars.element");
        assert_eq!(element["applies"], "function");
        assert_eq!(element["family"], "functions");
        assert_eq!(element["parameters"], json!([]));
    }

    #[test]
    fn pairs_serialize_the_kind_of_each_side() {
        // `LazyFrame.with_columns(**named_exprs)`: a column name for each
        // expression.
        assert_eq!(
            parameter(&view(), "LazyFrame.with_columns", "named_exprs")["kind"],
            json!({
                "kind": "pairs",
                "key": { "kind": "column" },
                "value": { "kind": "expression" },
                "orOne": null
            })
        );
        // `LazyFrame.cast(dtypes)`: a dtype for each column, or one dtype for every column.
        assert_eq!(
            parameter(&view(), "LazyFrame.cast", "dtypes")["kind"],
            json!({
                "kind": "pairs",
                "key": { "kind": "column" },
                "value": { "kind": "dtype" },
                "orOne": { "kind": "dtype" }
            })
        );
    }

    #[test]
    fn an_expression_parameter_that_a_named_context_position_holds_carries_the_context_position() {
        // The position the engine's tables name for the expression a parameter holds: the
        // positions of a step, and those inside an expression.
        let view = view();
        let cases = [
            (
                "LazyFrame.sort",
                "by",
                json!({ "kind": "outer", "name": "sort" }),
            ),
            (
                "LazyFrame.select",
                "exprs",
                json!({ "kind": "outer", "name": "select" }),
            ),
            (
                "LazyFrame.filter",
                "predicates",
                json!({ "kind": "outer", "name": "filter" }),
            ),
            (
                "LazyFrame.join",
                "left_on",
                json!({ "kind": "outer", "name": "join_left" }),
            ),
            (
                "LazyFrame.join",
                "right_on",
                json!({ "kind": "outer", "name": "join_right" }),
            ),
            (
                "LazyFrame.pivot",
                "aggregate_function",
                json!({ "kind": "outer", "name": "pivot_aggregate" }),
            ),
            (
                "Expr.over",
                "partition_by",
                json!({ "kind": "nested", "name": "over.partition_by" }),
            ),
            (
                "Expr.over",
                "order_by",
                json!({ "kind": "nested", "name": "over.order_by" }),
            ),
            (
                "polars.when",
                "predicates",
                json!({ "kind": "nested", "name": "condition.predicate" }),
            ),
            (
                "Then.otherwise",
                "statement",
                json!({ "kind": "nested", "name": "condition.value" }),
            ),
        ];
        for (id, name, position) in cases {
            assert_eq!(
                parameter(&view, id, name)["contextPosition"],
                position,
                "{id} {name}"
            );
        }
        // An argument of a method has no position of its own, nor has a parameter that is not
        // an expression.
        for (id, name) in [
            ("Expr.shift", "n"),
            ("Expr.sub", "other"),
            ("LazyFrame.pivot", "on"),
            ("LazyFrame.join", "how"),
        ] {
            assert_eq!(
                parameter(&view, id, name)["contextPosition"],
                Value::Null,
                "{id} {name}"
            );
        }
    }

    #[test]
    fn the_catalogue_lists_each_dtype_of_a_document_by_its_parts() {
        let listed = view()["listedDtypes"].clone();
        let simple = |name: &str| json!({ "kind": "simple", "name": name });
        let mut expected: Vec<Value> = ["Boolean", "Date", "Time"].map(simple).to_vec();
        // A dtype with parameters is listed as Python makes it where they are not given: a unit of
        // microseconds and no time zone. A list needs an inner dtype.
        expected.push(json!({ "kind": "datetime", "timeUnit": "us", "timeZone": null }));
        expected.push(json!({ "kind": "duration", "timeUnit": "us" }));
        expected.extend(
            [
                "Null",
                "String",
                "Binary",
                "Categorical",
                "Float16",
                "Float32",
                "Float64",
                "Int8",
                "Int16",
                "Int32",
                "Int64",
                "Int128",
                "UInt8",
                "UInt16",
                "UInt32",
                "UInt64",
                "UInt128",
            ]
            .map(simple),
        );
        expected.push(json!({ "kind": "list", "inner": simple("String") }));
        assert_eq!(listed, json!(expected));
    }

    #[test]
    fn a_parameter_carries_what_it_holds_by_default() {
        let view = view();
        let setting = |id: &str, name: &str, which: &str| parameter(&view, id, name)[which].clone();
        // Worked out from Python Polars' signatures: `join(how="inner", suffix="_right",
        // coalesce=None)` and `sort(descending=False)`, `shift(n=1)`.
        assert_eq!(
            setting("LazyFrame.join", "how", "defaultSetting"),
            json!({ "kind": "word", "value": "inner" })
        );
        assert_eq!(
            setting("LazyFrame.join", "suffix", "defaultSetting"),
            json!({ "kind": "string", "value": "_right", "shown": "_right" })
        );
        assert_eq!(
            setting("LazyFrame.sort", "descending", "defaultSetting"),
            json!({ "kind": "boolean", "value": false })
        );
        assert_eq!(
            setting("Expr.shift", "n", "defaultSetting"),
            json!({ "kind": "integer", "value": 1, "shown": "1" })
        );
        // Where Polars decides, or the parameter must be given, there is none.
        assert!(setting("LazyFrame.join", "coalesce", "defaultSetting").is_null());
        assert!(setting("LazyFrame.join", "other", "defaultSetting").is_null());
        // What a new part is first set to is the engine's to say when it is added, so no parameter
        // carries it.
        assert!(
            parameter(&view, "LazyFrame.join", "how")
                .get("functions")
                .is_none()
        );
    }

    #[test]
    fn families_come_in_the_order_they_are_offered() {
        let view = view();
        let keys: Vec<&str> = view["families"]
            .as_array()
            .expect("families")
            .iter()
            .map(|family| family["key"].as_str().expect("a key"))
            .collect();
        assert_eq!(
            keys,
            [
                "steps",
                "rows",
                "order",
                "cumulative",
                "rolling",
                "arithmetic",
                "maths",
                "trigonometry",
                "rounding",
                "aggregate",
                "temporal",
                "structs",
                "strings",
                "substrings",
                "search",
                "window",
                "grouped",
                "compare",
                "checks",
                "logic",
                "nulls",
                "conversion",
                "names",
                "functions",
                "condition"
            ]
        );
        assert_eq!(
            view["families"][0]["title"],
            "Steps · select, filter, with_columns, join"
        );
        // What an entry accepts on what it follows is the engine's to say through its offers, so
        // neither the groups of dtypes nor what an entry accepts of them is sent.
        assert!(view.get("dtypes").is_none());
        assert!(entry(&view, "Expr.shift").get("accepts").is_none());
    }

    #[test]
    fn entries_are_ordered_by_identifier() {
        let view = view();
        let ids: Vec<&str> = view["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .map(|entry| entry["id"].as_str().expect("an id"))
            .collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        assert!(ids.len() > 1);
        assert_eq!(ids, sorted);
    }

    #[test]
    fn a_language_file_without_a_word_rejects_the_catalogue_naming_it() {
        // An empty language file is a valid one that gives no word at all.
        let words = Words::parse("").expect("an empty file is a language file");
        let error = catalogue_view(&words).expect_err("the first family has no title");
        assert_eq!(
            serde_json::to_value(ErrorView::from(error)).expect("the error serializes"),
            json!({
                "kind": "failed",
                "message": "the language file gives no title of the family steps"
            })
        );
    }

    #[test]
    fn the_snapshot_is_what_the_command_returns() {
        crate::snapshot::check(&crate::snapshot::CATALOGUE, "catalogue.json", &view());
    }
}

#[cfg(test)]
pub(crate) mod fixtures;
