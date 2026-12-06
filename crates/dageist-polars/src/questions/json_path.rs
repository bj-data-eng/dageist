//! The check of a JSONPath text by the pinned Polars.
//!
//! Polars compiles the path with the parser of its own when `json_path_match` runs, a row or none,
//! so the probe runs the method on a table of one row of text, which is a path read and a null
//! matched, or the path refused in Polars' words.

use dageist_engine_contract::polars::PatternError;
use polars::prelude::{IntoLazy, col, df, lit};

/// Whether `text` is a JSON path that Polars can compile.
///
/// # Errors
///
/// Polars' own reason, where the text is none.
pub fn check_json_path(text: &str) -> Result<(), PatternError> {
    crate::startup::ensure();
    df!("t" => ["{}"])
        .map_err(|error| PatternError::new(error.to_string()))?
        .lazy()
        .select([col("t").str().json_path_match(lit(text))])
        .collect()
        .map(drop)
        .map_err(|error| PatternError::new(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::check_json_path;

    #[test]
    fn a_path_polars_compiles_is_read() {
        for path in [
            "$",
            "$.a",
            "$..a",
            "$['a']",
            "$.a[0]",
            "$.*",
            "$.a[?(@.b>1)]",
        ] {
            assert!(check_json_path(path).is_ok(), "{path}");
        }
    }

    #[test]
    fn a_path_polars_cannot_compile_is_refused_in_its_words() {
        for path in ["", "a", "$.", "$..", "$[", "$.a[", " $.a", "@.a", "$$"] {
            let error = check_json_path(path).expect_err(path);
            assert!(!error.reason().is_empty(), "{path}");
        }
    }
}
