//! The check of a JSONPath string by the pinned Polars.
//!
//! Polars compiles the path with its own parser when `json_path_match` is executed, whether the
//! table has rows or not, so the probe executes the method on a table of one row of a string,
//! which gives a path parsed and a null matched, or the path refused in Polars' words.

use dageist_engine_contract::polars::PatternError;
use polars::prelude::{IntoLazy, col, df, lit};

/// Whether `json_path` is a JSON path that Polars can compile.
///
/// # Errors
///
/// Polars' own reason, where the string is not one.
pub fn check_json_path(json_path: &str) -> Result<(), PatternError> {
    crate::startup::ensure();
    df!("t" => ["{}"])
        .map_err(|error| PatternError::new(error.to_string()))?
        .lazy()
        .select([col("t").str().json_path_match(lit(json_path))])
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
