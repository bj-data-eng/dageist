//! The doc comments of an enum and of its variants, read from the text of its source file, for a
//! test that writes a reference page from them.
//!
//! The reader reads the lines of the file. It reads an enum that `rustfmt` formats: the declaration
//! `pub enum Name {` on one line, a variant at the first indentation of the body, and the closing
//! brace of the enum at the indentation of the declaration.

/// The doc comments of one enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnumDocs {
    /// The doc comment of the enum.
    pub doc: String,
    /// The name and the doc comment of each variant, in the order of the source.
    pub variants: Vec<(String, String)>,
}

impl EnumDocs {
    /// The doc comment of the variant `name`.
    ///
    /// # Panics
    ///
    /// When the enum has no variant `name`.
    #[must_use]
    pub fn variant(&self, name: &str) -> &str {
        self.variants
            .iter()
            .find(|(variant, _)| variant == name)
            .map(|(_, doc)| doc.as_str())
            .unwrap_or_else(|| panic!("the enum has no variant {name}"))
    }

    /// The names of the variants, in the order of the source.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.variants
            .iter()
            .map(|(name, _)| name.as_str())
            .collect()
    }
}

/// Reads the doc comments of `pub enum <name>` and of its variants from `source`.
///
/// A doc comment is Markdown. The lines of a paragraph join with a space, and a blank line
/// separates two paragraphs. An intra-doc link of rustdoc becomes its text: ``[`Kind::Value`]``
/// becomes `` `Kind::Value` ``, and ``[takes none](Parameter::takes_no_time_zone)`` becomes
/// `takes none`. A link to a URL or to a file stays a link.
///
/// # Panics
///
/// When `source` declares no `pub enum <name>`, or when the enum or one of its variants has no
/// doc comment.
#[must_use]
pub fn enum_docs(source: &str, name: &str) -> EnumDocs {
    let lines: Vec<&str> = source.lines().collect();
    let declaration = format!("pub enum {name} {{");
    let start = lines
        .iter()
        .position(|line| line.trim_start() == declaration)
        .unwrap_or_else(|| panic!("the source declares no `pub enum {name}`"));
    let indentation = indentation_of(lines[start]);

    let mut above = Vec::new();
    for line in lines[..start].iter().rev() {
        let line = line.trim_start();
        if let Some(text) = doc_text(line) {
            above.push(text);
        } else if !line.starts_with("#[") {
            break;
        }
    }
    above.reverse();
    let doc = paragraphs(&above);
    assert!(!doc.is_empty(), "the enum {name} has no doc comment");

    let mut variants = Vec::new();
    let mut pending = Vec::new();
    let mut depth = 0_i32;
    for line in &lines[start + 1..] {
        let trimmed = line.trim_start();
        if depth == 0 && trimmed.starts_with('}') && indentation_of(line) == indentation {
            return EnumDocs { doc, variants };
        }
        if depth == 0 {
            if let Some(text) = doc_text(trimmed) {
                pending.push(text);
                continue;
            }
            if trimmed.starts_with("#[") || trimmed.starts_with("//") || trimmed.is_empty() {
                continue;
            }
            let variant: String = trimmed
                .chars()
                .take_while(|character| character.is_alphanumeric() || *character == '_')
                .collect();
            let text = paragraphs(&pending);
            assert!(
                !text.is_empty(),
                "the variant {name}::{variant} has no doc comment"
            );
            variants.push((variant, text));
            pending.clear();
        }
        if !trimmed.starts_with("//") {
            depth += opened(trimmed);
        }
    }
    panic!("the enum {name} has no closing brace");
}

/// The number of brackets and braces that `line` opens, less the number it closes.
fn opened(line: &str) -> i32 {
    line.chars()
        .map(|character| match character {
            '(' | '{' | '[' => 1,
            ')' | '}' | ']' => -1,
            _ => 0,
        })
        .sum()
}

fn indentation_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The text of a doc comment line, without `///` and the space after it.
fn doc_text(line: &str) -> Option<&str> {
    let text = line.strip_prefix("///")?;
    Some(text.strip_prefix(' ').unwrap_or(text))
}

/// The lines of a doc comment as paragraphs, with each intra-doc link written as its text.
fn paragraphs(lines: &[&str]) -> String {
    let mut text = String::new();
    let mut paragraph_ends = false;
    for line in lines {
        if line.trim().is_empty() {
            paragraph_ends = !text.is_empty();
            continue;
        }
        if paragraph_ends {
            text.push_str("\n\n");
            paragraph_ends = false;
        } else if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line.trim());
    }
    without_intra_doc_links(&text)
}

/// `text` with each intra-doc link written as its text.
fn without_intra_doc_links(text: &str) -> String {
    let mut written = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        written.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find(']') else {
            written.push_str(&rest[open..]);
            return written;
        };
        let label = &after[..close];
        let next = &after[close + 1..];
        if let Some(target) = next
            .strip_prefix('(')
            .and_then(|target| target.split_once(')'))
            .filter(|(target, _)| is_a_path_of_items(target))
        {
            written.push_str(label);
            rest = target.1;
        } else if label.starts_with('`') && label.ends_with('`') && !next.starts_with('(') {
            written.push_str(label);
            rest = next;
        } else {
            written.push('[');
            rest = after;
        }
    }
    written.push_str(rest);
    written
}

/// Whether `target` names an item, as `Self::Grouped` or `super::left_out`, and not a URL or a
/// file.
fn is_a_path_of_items(target: &str) -> bool {
    !target.is_empty()
        && target
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_' || character == ':')
}

#[cfg(test)]
mod tests {
    use super::enum_docs;

    const SOURCE: &str = "\
/// Not this one.
pub enum Other {
    /// No.
    No,
}

/// What a value holds.
///
/// A second paragraph.
#[derive(Debug)]
pub enum Holds {
    /// One value, as [`Holds::Many`] is not.
    One,
    /// Several values: see [the other](Self::One) and
    /// [the docs](https://example.com/docs).
    #[allow(dead_code)]
    Many(&'static [u8]),
    /// A struct variant.
    Pair {
        /// A field doc that is no variant's.
        left: u8,
    },
}
";

    #[test]
    fn the_docs_of_an_enum_and_its_variants_are_read_in_the_order_of_the_source() {
        let docs = enum_docs(SOURCE, "Holds");
        assert_eq!(docs.doc, "What a value holds.\n\nA second paragraph.");
        assert_eq!(docs.names(), ["One", "Many", "Pair"]);
        assert_eq!(docs.variant("One"), "One value, as `Holds::Many` is not.");
        assert_eq!(
            docs.variant("Many"),
            "Several values: see the other and [the docs](https://example.com/docs)."
        );
        assert_eq!(docs.variant("Pair"), "A struct variant.");
    }

    #[test]
    #[should_panic(expected = "the variant Bare::Undocumented has no doc comment")]
    fn a_variant_without_a_doc_comment_is_refused() {
        let _ = enum_docs(
            "/// Bare.\npub enum Bare {\n    /// Has one.\n    Documented,\n    Undocumented,\n}\n",
            "Bare",
        );
    }

    #[test]
    #[should_panic(expected = "the source declares no `pub enum Missing`")]
    fn an_enum_that_the_source_does_not_declare_is_refused() {
        let _ = enum_docs(SOURCE, "Missing");
    }
}
