//! What a format string of chrono, such as `date_format` of a CSV writer, writes as it is.

use chrono::format::{Item, StrftimeItems};

/// The text that `format` writes whatever the value is: its characters outside the specifiers,
/// those of `%%`, `%n` and `%t`, and those that a composite specifier such as `%F` or `%T` puts
/// between its parts. What a specifier writes of a value is not held, the `.` of `%.f` and the
/// `:` of `%:z` among it.
///
/// The format is read by chrono, which Polars formats by.
#[must_use]
pub fn literal_text(format: &str) -> String {
    StrftimeItems::new(format)
        .filter_map(|item| match item {
            Item::Literal(text) | Item::Space(text) => Some(text.to_owned()),
            Item::OwnedLiteral(text) | Item::OwnedSpace(text) => Some(text.into()),
            Item::Numeric(..) | Item::Fixed(..) | Item::Error => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::literal_text;

    /// Each expected text is what chrono documents for the specifier.
    #[test]
    fn the_literal_text_is_what_the_format_writes_whatever_the_value_is() {
        for (format, text) in [
            ("", ""),
            ("a, b", "a, b"),
            ("\"%Y'", "\"'"),
            ("%Y%m%d", ""),
            ("%d/%m/%Y", "//"),
            ("%%", "%"),
            ("%n%t", "\n\t"),
            ("%F", "--"),
            ("%D", "//"),
            ("%R", ":"),
            ("%T", "::"),
            ("%-d %_m", " "),
            ("%.3f%:z", ""),
            // A specifier that chrono does not read writes nothing.
            ("%Q,", ","),
        ] {
            assert_eq!(literal_text(format), text, "{format:?}");
        }
    }
}
