//! Writes the reference page of the catalogue, `docs/reference/catalogue.md`, from the entries of
//! `dageist-catalog`, the doc comments of its enums and the words of `en.toml`.
//!
//! The test compares the page that it writes with the committed page. With
//! `DAGEIST_REFRESH_CATALOGUE_REFERENCE` set, it writes the committed page.

use std::fmt::Write as _;
use std::path::PathBuf;

use dageist_catalog::{
    Applies, Dtypes, Entry, Family, Held, Kind, Parameter, ParameterDefault, Reason, Shape,
    ValueType, Variadic, entries, left_out, omitted_forms,
};
use dageist_editor::catalog::{Words, english};
use dageist_test_support::doc_comments::{EnumDocs, enum_docs};

const REFRESH: &str = "DAGEIST_REFRESH_CATALOGUE_REFERENCE";
const REFRESH_COMMAND: &str = "DAGEIST_REFRESH_CATALOGUE_REFERENCE=1 cargo test --offline --locked \
                               -p dageist-editor --test catalogue_reference";
const PAGE: &str = "docs/reference/catalogue.md";

/// The source files, as a link from `docs/reference/` and as a path from the crate.
const LIB: (&str, &str) = (
    "../../crates/dageist-catalog/src/lib.rs",
    "../dageist-catalog/src/lib.rs",
);
const ENTRIES: &str = "../../crates/dageist-catalog/src/entries.rs";
const LEFT_OUT: (&str, &str) = (
    "../../crates/dageist-catalog/src/left_out.rs",
    "../dageist-catalog/src/left_out.rs",
);
const OMITTED: &str = "../../crates/dageist-catalog/src/omitted.rs";
const WORDS: &str = "../../crates/dageist-editor/src/catalog/en.toml";
const WRITER: &str = "../../crates/dageist-editor/tests/catalogue_reference.rs";

fn crate_path(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn docs_of(source: (&str, &str), name: &str) -> EnumDocs {
    let text = std::fs::read_to_string(crate_path(source.1))
        .unwrap_or_else(|error| panic!("{} is not read: {error}", source.1));
    enum_docs(&text, name)
}

/// One kind of each variant, in the order of lib.rs, for the table of the kinds. The second
/// kind of an expression shows its form with dtype groups. The table writes a [`Kind::Value`] as
/// a link to the literal types.
const KINDS: [&[Kind]; 15] = [
    &[
        Kind::Expression(&[Dtypes::Any]),
        Kind::Expression(&[Dtypes::Numeric]),
    ],
    &[Kind::Column],
    &[Kind::Field],
    &[Kind::Value(ValueType::Any)],
    &[Kind::Boolean],
    &[Kind::Choice(&[])],
    &[Kind::Dtype],
    &[Kind::Duration],
    &[Kind::Pattern],
    &[Kind::TimeZone],
    &[Kind::Table],
    &[Kind::Path],
    &[Kind::Pairs(
        &Kind::Column,
        &Kind::Expression(&[Dtypes::Any]),
    )],
    &[Kind::ColumnDtypes],
    &[Kind::Held(Held::NotYetOffered)],
];

/// The name of the variant of `kind`, such as `Expression`.
fn variant_name(kind: Kind) -> String {
    let written = format!("{kind:?}");
    written
        .split_once('(')
        .map_or(written.as_str(), |(name, _)| name)
        .to_owned()
}

/// What a signature writes for the dtype groups of an expression, the words of a choice and the
/// kinds of pairs.
#[derive(Clone, Copy)]
enum Writes<'a> {
    /// The names that `en.toml` gives the groups, the words of the choice and the kinds of the
    /// pairs.
    Names(&'a Words),
    /// A placeholder for each, as the table of the kinds writes them.
    Placeholders,
}

/// How a signature writes `kind`.
fn kind_in_a_signature(kind: Kind, words: &Words) -> String {
    kind_form(kind, Writes::Names(words))
}

/// How a signature writes `kind`, with the names or the placeholders of `writes`. The match names
/// every kind, so a new kind fails to compile here until the page writes it.
fn kind_form(kind: Kind, writes: Writes<'_>) -> String {
    match kind {
        Kind::Expression([Dtypes::Any]) => "expr".to_owned(),
        Kind::Expression(groups) => match writes {
            Writes::Names(words) => format!("expr[{}]", group_names(groups, words).join(", ")),
            Writes::Placeholders => "expr[group, …]".to_owned(),
        },
        Kind::Column => "column".to_owned(),
        Kind::Field => "field".to_owned(),
        Kind::Value(value) => value_in_a_signature(value).to_owned(),
        Kind::Boolean => "bool".to_owned(),
        Kind::Choice(choices) => match writes {
            Writes::Names(_) => format!(
                "Literal[{}]",
                choices
                    .iter()
                    .map(|choice| format!("'{choice}'"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Writes::Placeholders => "Literal['word', …]".to_owned(),
        },
        Kind::Dtype => "dtype".to_owned(),
        Kind::Duration => "duration".to_owned(),
        Kind::Pattern => "pattern".to_owned(),
        Kind::TimeZone => "time_zone".to_owned(),
        Kind::Table => "table".to_owned(),
        Kind::Path => "path".to_owned(),
        Kind::Pairs(key, value) => match writes {
            Writes::Names(_) => format!(
                "dict[{}, {}]",
                kind_form(*key, writes),
                kind_form(*value, writes)
            ),
            Writes::Placeholders => "dict[key, value]".to_owned(),
        },
        Kind::ColumnDtypes => "column_dtypes".to_owned(),
        Kind::Held(held) => match writes {
            Writes::Names(_) => format!("held[{held:?}]"),
            Writes::Placeholders => "held[reason]".to_owned(),
        },
    }
}

/// How a signature writes a literal of the type `value`.
const fn value_in_a_signature(value: ValueType) -> &'static str {
    match value {
        ValueType::Integer => "int",
        ValueType::Float => "float",
        ValueType::String => "str",
        ValueType::Date => "date",
        ValueType::Any => "literal",
        ValueType::AnyOrList => "literal | list[literal]",
    }
}

fn group_names(groups: &[Dtypes], words: &Words) -> Vec<String> {
    groups
        .iter()
        .map(|group| {
            words
                .dtypes_name(*group)
                .unwrap_or_else(|| panic!("en.toml names no dtype group {}", group.key()))
                .to_owned()
        })
        .collect()
}

/// The Python name of the call of an entry: its identifier without the owner.
fn call_name(entry: &Entry) -> &'static str {
    let id = entry.id().as_str();
    id.split_once('.').map_or(id, |(_, name)| name)
}

/// The signature of an entry, as Python writes one, with the kind of each parameter.
fn signature(entry: &Entry, words: &Words) -> String {
    let mut written = Vec::new();
    let mut named_only = false;
    for parameter in entry.parameters() {
        let item = match parameter.variadic() {
            Some(Variadic::Args) => {
                named_only = true;
                format!(
                    "*{}: {}",
                    parameter.name(),
                    kind_in_a_signature(parameter.kind(), words)
                )
            }
            Some(Variadic::Kwargs) => {
                let value = match parameter.kind() {
                    Kind::Pairs(_, value) => *value,
                    other => other,
                };
                format!(
                    "**{}: {}",
                    parameter.name(),
                    kind_in_a_signature(value, words)
                )
            }
            None => {
                if parameter.is_keyword_only() && !named_only {
                    named_only = true;
                    written.push("*".to_owned());
                }
                parameter_in_a_signature(parameter, words)
            }
        };
        written.push(item);
    }
    format!("{}({})", call_name(entry), written.join(", "))
}

fn parameter_in_a_signature(parameter: &Parameter, words: &Words) -> String {
    let kind = kind_in_a_signature(parameter.kind(), words);
    let shaped = match parameter.shape() {
        Shape::One if parameter.takes_none() => format!("{kind} | None"),
        Shape::One => kind,
        Shape::Many => format!("list[{kind}]"),
        Shape::PerItem(_) => format!("{kind} | list[{kind}]"),
    };
    match parameter.default() {
        ParameterDefault::Required => format!("{}: {shaped}", parameter.name()),
        ParameterDefault::Python(default) => {
            format!("{}: {shaped} = {default}", parameter.name())
        }
    }
}

/// `text` as the text of one cell of a table: one line, with each `|` escaped.
fn cell(text: &str) -> String {
    text.replace("\n\n", " ")
        .replace('\n', " ")
        .replace('|', "\\|")
}

fn code(text: &str) -> String {
    format!("`{text}`")
}

/// The anchor GitHub gives a heading of one word.
fn anchor(heading: &str) -> String {
    heading.to_lowercase()
}

fn page() -> String {
    let words = english();
    let families = docs_of(LIB, "Family");
    let applies = docs_of(LIB, "Applies");
    let dtypes = docs_of(LIB, "Dtypes");
    let values = docs_of(LIB, "ValueType");
    let kinds = docs_of(LIB, "Kind");
    let held = docs_of(LIB, "Held");
    let reasons = docs_of(LEFT_OUT, "Reason");

    let kind_names: Vec<String> = KINDS
        .iter()
        .map(|row| {
            let name = variant_name(row[0]);
            assert!(
                row.iter().all(|kind| variant_name(*kind) == name),
                "each row of KINDS holds one variant"
            );
            name
        })
        .collect();
    assert_eq!(
        kinds.names(),
        kind_names,
        "the page writes each kind of parameter of lib.rs, in its order"
    );
    let mut page = String::new();
    let out = &mut page;

    out.push_str("# Catalogue\n\n");
    out.push_str(
        "This page lists each Polars operation that the catalogue offers, with its parameters and \
         words, and each item that the catalogue leaves out.\n\n",
    );
    let _ = write!(
        out,
        "> Written by the test `the_catalogue_reference_is_what_the_catalogue_says` in \
         [`catalogue_reference.rs`]({WRITER}), from the catalogue of `dageist-catalog` and the \
         words of [`en.toml`]({WORDS}). Do not edit this page. To refresh it, run:\n>\n\
         > ```sh\n> {REFRESH_COMMAND}\n> ```\n\n"
    );
    let _ = write!(
        out,
        "The page condenses the source. Each entry has one row, and a Python-style signature \
         gives its parameters. The hints of the parameters are in [`en.toml`]({WORDS}). The \
         comment before `LEFT_OUT` in [`left_out.rs`]({}) explains the `NeverOffered` items and \
         some `NotYetCatalogued` items in more detail.\n\n",
        LEFT_OUT.0
    );

    out.push_str("## Families\n\n");
    let _ = write!(out, "{}\n\n", families.doc);
    out.push_str(
        "This table lists the families in the order that the step editor offers them. A section \
         for each family follows, in the same order.\n\n",
    );
    out.push_str("| Family | Title in the step editor | Entries |\n| --- | --- | --- |\n");
    for family in Family::ALL {
        let name = format!("{family:?}");
        let _ = writeln!(
            out,
            "| [{}](#{}) | {} | {} |",
            code(&name),
            anchor(&name),
            cell(family_title(family, words)),
            entries()
                .iter()
                .filter(|entry| entry.family() == family)
                .count()
        );
    }
    out.push('\n');
    out.push_str(
        "In a signature, `list[T]` is an ordered list of `T`, and `T | list[T]` is one `T` or one \
         for each item of another parameter. A parameter after `*` takes its argument by name. \
         The section [Parameter kinds](#parameter-kinds) gives the other names of a signature. \
         The column `Accepts` gives the dtype groups that a method takes for its receiver.\n\n",
    );

    for family in Family::ALL {
        family_section(out, family, &families, words);
    }

    out.push_str("## What an entry applies to\n\n");
    let _ = write!(out, "{}\n\n", applies.doc);
    out.push_str("| Applies to | Entries | Description |\n| --- | --- | --- |\n");
    let mut applies_rows: Vec<(String, usize)> = Applies::ALL
        .iter()
        .map(|kind| {
            (
                format!("{kind:?}"),
                entries()
                    .iter()
                    .filter(|entry| entry.applies() == *kind)
                    .count(),
            )
        })
        .collect();
    applies_rows.sort();
    for (name, count) in applies_rows {
        let _ = writeln!(
            out,
            "| [{}]({}) | {count} | {} |",
            code(&name),
            LIB.0,
            cell(applies.variant(&name))
        );
    }
    out.push('\n');

    out.push_str("## Dtype groups\n\n");
    let _ = write!(out, "{}\n\n", dtypes.doc);
    out.push_str("| Group | Name | Hint | Description |\n| --- | --- | --- | --- |\n");
    let mut groups: Vec<Dtypes> = Dtypes::ALL.to_vec();
    groups.sort_by_key(|group| format!("{group:?}"));
    for group in groups {
        let name = format!("{group:?}");
        let _ = writeln!(
            out,
            "| [{}]({}) | {} | {} | {} |",
            code(&name),
            LIB.0,
            code(words.dtypes_name(group).expect("en.toml names every group")),
            cell(
                words
                    .dtypes_hint(group)
                    .expect("en.toml gives every group a hint")
            ),
            cell(dtypes.variant(&name))
        );
    }
    out.push('\n');

    out.push_str("## Parameter kinds\n\n");
    let _ = write!(out, "{}\n\n", kinds.doc);
    out.push_str("| Kind | In a signature | Description |\n| --- | --- | --- |\n");
    let mut kind_rows: Vec<(String, String)> = KINDS
        .iter()
        .map(|row| {
            let written = if matches!(row[0], Kind::Value(_)) {
                "[the literal type](#literal-types)".to_owned()
            } else {
                row.iter()
                    .map(|kind| code(&kind_form(*kind, Writes::Placeholders)))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            (variant_name(row[0]), written)
        })
        .collect();
    kind_rows.sort_unstable();
    for (name, written) in kind_rows {
        let _ = writeln!(
            out,
            "| [{}]({}) | {} | {} |",
            code(&name),
            LIB.0,
            cell(&written),
            cell(kinds.variant(&name))
        );
    }
    out.push('\n');

    out.push_str("## Literal types\n\n");
    let _ = write!(out, "{}\n\n", values.doc);
    out.push_str("| Type | In a signature | Description |\n| --- | --- | --- |\n");
    let mut value_rows: Vec<ValueType> = ValueType::ALL.to_vec();
    value_rows.sort_by_key(|value| format!("{value:?}"));
    for value in value_rows {
        let name = format!("{value:?}");
        let _ = writeln!(
            out,
            "| [{}]({}) | {} | {} |",
            code(&name),
            LIB.0,
            cell(&code(value_in_a_signature(value))),
            cell(values.variant(&name))
        );
    }
    out.push('\n');

    held_section(out, &held);
    left_out_section(out, &reasons);
    omitted_section(out);
    page
}

/// The table of why a parameter is held, with the count of the parameters held for each reason.
fn held_section(out: &mut String, reasons: &EnumDocs) {
    out.push_str("## Held parameters\n\n");
    let _ = write!(out, "{}\n\n", reasons.doc);
    out.push_str("| Reason | Parameters | Description |\n| --- | --- | --- |\n");
    for name in reasons.names() {
        let count = entries()
            .iter()
            .flat_map(Entry::parameters)
            .filter(|parameter| {
                matches!(parameter.kind(), Kind::Held(held) if format!("{held:?}") == name)
            })
            .count();
        let _ = writeln!(
            out,
            "| [{}]({}) | {count} | {} |",
            code(name),
            LIB.0,
            cell(reasons.variant(name))
        );
    }
    out.push('\n');
}

fn family_title(family: Family, words: &Words) -> &str {
    words
        .family_title(family)
        .unwrap_or_else(|| panic!("en.toml gives the family {} no title", family.key()))
}

fn family_section(out: &mut String, family: Family, families: &EnumDocs, words: &Words) {
    let name = format!("{family:?}");
    let members: Vec<&Entry> = entries()
        .iter()
        .filter(|entry| entry.family() == family)
        .collect();
    let _ = write!(
        out,
        "### {name}\n\n{}\n\nThe step editor shows this family as \"{}\".\n\n",
        families.variant(&name),
        family_title(family, words)
    );
    let heads = members
        .iter()
        .any(|entry| words.entry_head(entry.id()).is_some());
    let accepts = members.iter().any(|entry| !entry.accepts().is_empty());
    let mut columns = vec!["Entry"];
    if heads {
        columns.push("Title in the step editor");
    }
    columns.push("Signature");
    if accepts {
        columns.push("Accepts");
    }
    columns.push("Hint");
    let _ = writeln!(
        out,
        "| {} |\n|{}",
        columns.join(" | "),
        " --- |".repeat(columns.len())
    );
    for entry in members {
        let id = entry.id();
        let mut row = vec![format!("[{}]({ENTRIES})", code(id.as_str()))];
        if heads {
            row.push(cell(words.entry_head(id).unwrap_or("")));
        }
        row.push(cell(&code(&signature(entry, words))));
        if accepts {
            row.push(
                group_names(entry.accepts(), words)
                    .iter()
                    .map(|name| code(name))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
        row.push(cell(words.entry_hint(id).unwrap_or_else(|| {
            panic!("en.toml gives the entry {} no hint", id.as_str())
        })));
        let _ = writeln!(out, "| {} |", row.join(" | "));
    }
    out.push('\n');
}

fn left_out_section(out: &mut String, reasons: &EnumDocs) {
    let items = left_out();
    out.push_str("## Left-out items\n\n");
    let _ = write!(
        out,
        "{} Each item of the inventory has an entry or a row in this \
         section.\n\n",
        reasons.doc
    );
    out.push_str("| Reason | Items | Description |\n| --- | --- | --- |\n");
    let mut reason_rows: Vec<(String, usize)> = reasons
        .names()
        .into_iter()
        .map(|name| {
            (
                name.to_owned(),
                items
                    .iter()
                    .filter(|item| reason_name(item.reason()) == name)
                    .count(),
            )
        })
        .collect();
    reason_rows.sort();
    for (name, count) in reason_rows {
        let _ = writeln!(
            out,
            "| [{}]({}) | {count} | {} |",
            code(&name),
            LEFT_OUT.0,
            cell(reasons.variant(&name))
        );
    }
    out.push('\n');
    out.push_str("| Item | Reason |\n| --- | --- |\n");
    let mut rows: Vec<(&str, String)> = items
        .iter()
        .map(|item| (item.id(), reason_name(item.reason())))
        .collect();
    rows.sort();
    for (id, reason) in rows {
        let _ = writeln!(
            out,
            "| [{}]({}) | {} |",
            code(id),
            LEFT_OUT.0,
            code(&reason)
        );
    }
    out.push('\n');
}

/// The name of the variant of `reason`. The match names every reason, so a new reason fails to
/// compile here until the page writes it.
fn reason_name(reason: Reason) -> String {
    match reason {
        Reason::Deprecated
        | Reason::TakesPythonFunction
        | Reason::PythonObject
        | Reason::NeverOffered
        | Reason::NotYetCatalogued => format!("{reason:?}"),
    }
}

fn omitted_section(out: &mut String) {
    out.push_str("## Omitted forms\n\n");
    out.push_str(
        "Each row is a form of a parameter that Polars deprecates. The entry is in the catalogue, \
         and the engine refuses the form with the rule of the row.\n\n",
    );
    out.push_str(
        "| Entry | Parameter | Form | Rule | Polars issue | Bug |\n\
         | --- | --- | --- | --- | --- | --- |\n",
    );
    let mut forms = omitted_forms().to_vec();
    forms.sort_by_key(|form| (form.entry(), form.parameter()));
    for form in forms {
        let issue = form
            .issue()
            .split_once('#')
            .map(|(repository, number)| {
                format!(
                    "[{}](https://github.com/{repository}/issues/{number})",
                    code(form.issue())
                )
            })
            .unwrap_or_else(|| code(form.issue()));
        let _ = writeln!(
            out,
            "| [{}]({OMITTED}) | {} | {} | {} | {issue} | {} |",
            code(form.entry()),
            code(form.parameter()),
            cell(form.form()),
            code(form.rule()),
            cell(form.bug().unwrap_or(""))
        );
    }
}

#[test]
fn the_catalogue_reference_is_what_the_catalogue_says() {
    let written = page();
    let path = crate_path("../..").join(PAGE);
    if std::env::var_os(REFRESH).is_some() {
        std::fs::create_dir_all(path.parent().expect("the page is in a folder"))
            .expect("the folder of the page exists");
        std::fs::write(&path, &written).expect("the page is written");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    if committed != written {
        let line = committed
            .lines()
            .zip(written.lines())
            .position(|(left, right)| left != right)
            .unwrap_or_else(|| committed.lines().count().min(written.lines().count()))
            + 1;
        panic!(
            "{PAGE} is not what the catalogue says, from line {line}. Refresh it with: \
             {REFRESH_COMMAND}"
        );
    }
}
