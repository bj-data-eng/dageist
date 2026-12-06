//! How an exponentially weighted method is told how fast the weights fall.
//!
//! Python's `ewm_mean`, `ewm_sum`, `ewm_std` and `ewm_var` take the decay as one of four numbers,
//! `com`, `span`, `half_life` and `alpha`, of which exactly one is given, and `_prepare_alpha`
//! checks the one given against its range and turns it into the smoothing factor `alpha` that Polars
//! is asked with. Python raises each refusal before Polars runs, so it is the catalogue's to state,
//! once, in Python's own words: the ranges, the formulas and the refusals here are what the rule of
//! the walk and the builder of the engine both read.

use std::fmt::Write as _;

/// A way of giving the decay: a parameter of the four methods over the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decay {
    /// The centre of mass, `com >= 0`: `alpha = 1 / (1 + com)`.
    Com,
    /// The span, `span >= 1`: `alpha = 2 / (span + 1)`.
    Span,
    /// The half-life, `half_life > 0`: `alpha = 1 - exp(-ln(2) / half_life)`.
    HalfLife,
    /// The smoothing factor itself, `0 < alpha <= 1`.
    Alpha,
}

impl Decay {
    /// Every way, in the order Python's signature lists them.
    pub const ALL: [Self; 4] = [Self::Com, Self::Span, Self::HalfLife, Self::Alpha];

    /// The name of the parameter, as Python names it.
    #[must_use]
    pub const fn parameter(self) -> &'static str {
        match self {
            Self::Com => "com",
            Self::Span => "span",
            Self::HalfLife => "half_life",
            Self::Alpha => "alpha",
        }
    }

    /// The way the parameter named `name` gives the decay, if it does.
    #[must_use]
    pub fn of_parameter(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|way| way.parameter() == name)
    }

    /// Whether a step that gives no decay is given this one: the centre of mass, which is the way
    /// Python's own documentation starts from.
    #[must_use]
    pub const fn is_given_where_none_is(self) -> bool {
        matches!(self, Self::Com)
    }

    /// The smoothing factor `number` gives, as Python's `_prepare_alpha` works it out, or the words
    /// it refuses it with, Python's own.
    ///
    /// # Errors
    ///
    /// Where `number` is outside the range of the way: below nothing for the centre of mass, below
    /// one for the span, nothing or below for the half-life, and nothing or below or above one for
    /// the smoothing factor itself.
    pub fn alpha(self, number: f64) -> Result<f64, String> {
        let found = python_repr(number);
        match self {
            Self::Com if number < 0.0 => Err(format!("require `com` >= 0 (found {found})")),
            Self::Com => Ok(1.0 / (1.0 + number)),
            Self::Span if number < 1.0 => Err(format!("require `span` >= 1 (found {found})")),
            Self::Span => Ok(2.0 / (number + 1.0)),
            Self::HalfLife if number <= 0.0 => {
                Err(format!("require `half_life` > 0 (found {found})"))
            }
            Self::HalfLife => Ok(1.0 - (-(2.0_f64.ln()) / number).exp()),
            Self::Alpha if !(0.0 < number && number <= 1.0) => {
                Err(format!("require 0 < `alpha` <= 1 (found {found})"))
            }
            Self::Alpha => Ok(number),
        }
    }
}

/// The smoothing factor of the decay given, which `_prepare_alpha` works out, or Python's refusal
/// of what is given: none of the four, or more than one, or one outside its range.
///
/// # Errors
///
/// Python's words for the refusal.
pub fn alpha_of(given: &[(Decay, f64)]) -> Result<f64, String> {
    match given {
        [] => Err("one of `com`, `span`, `half_life`, or `alpha` must be set".to_owned()),
        [(way, number)] => way.alpha(*number),
        _ => Err(
            "parameters `com`, `span`, `half_life`, and `alpha` are mutually exclusive".to_owned(),
        ),
    }
}

/// The number as Python's `repr` writes it, which its refusals say what they found with: the
/// shortest digits that read back as the number, in the fixed notation of `1e-4` up to `1e16` and
/// in the scientific one beyond, with a point and a zero after a whole number, and an exponent of
/// at least two digits.
#[must_use]
pub fn python_repr(number: f64) -> String {
    if number.is_nan() {
        return "nan".to_owned();
    }
    if number.is_infinite() {
        return if number < 0.0 { "-inf" } else { "inf" }.to_owned();
    }
    // Rust's `{:e}` writes the shortest digits that read back, as `d.ddde<exponent>`.
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("a number in scientific notation has an exponent");
    let exponent: i32 = exponent.parse().expect("an exponent is a whole number");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if number.is_sign_negative() { "-" } else { "" };
    let mut written = String::from(sign);
    if number == 0.0 {
        written.push_str("0.0");
    } else if (-4..16).contains(&exponent) {
        if exponent >= 0 {
            let whole = usize::try_from(exponent).expect("a non-negative exponent") + 1;
            let padded = format!("{digits:0<whole$}");
            let (whole_part, fraction) = padded.split_at(whole);
            written.push_str(whole_part);
            written.push('.');
            written.push_str(if fraction.is_empty() { "0" } else { fraction });
        } else {
            written.push_str("0.");
            for _ in 0..(-exponent - 1) {
                written.push('0');
            }
            written.push_str(&digits);
        }
    } else {
        written.push_str(&digits[..1]);
        if digits.len() > 1 {
            written.push('.');
            written.push_str(&digits[1..]);
        }
        let _ = write!(
            written,
            "e{}{:02}",
            if exponent < 0 { '-' } else { '+' },
            exponent.abs()
        );
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers and what Python's `repr` writes of each, as `python -I` printed them.
    #[test]
    fn a_number_is_written_as_python_writes_it() {
        for (number, written) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.5, "0.5"),
            (1e16, "1e+16"),
            (1e15, "1000000000000000.0"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (5e-324, "5e-324"),
            (1.797_693_134_862_315_7e308, "1.7976931348623157e+308"),
            (123_456_789_012_345_680.0, "1.2345678901234568e+17"),
            (0.1, "0.1"),
            (2.5, "2.5"),
            (1.5e-7, "1.5e-07"),
            (100.0, "100.0"),
            (300.0, "300.0"),
            (-1.0, "-1.0"),
            (-1.5, "-1.5"),
            (0.999_999_9, "0.9999999"),
            (1.000_000_000_000_000_2, "1.0000000000000002"),
            (2.225_073_858_507_201_4e-308, "2.2250738585072014e-308"),
            (9_007_199_254_740_992.0, "9007199254740992.0"),
            (4_294_967_296.0, "4294967296.0"),
        ] {
            assert_eq!(python_repr(number), written, "{number:?}");
        }
    }

    /// What `_prepare_alpha` of Python's Polars 2.2.0 gave for one parameter, as `python -I` printed
    /// it.
    #[test]
    fn the_decay_becomes_the_smoothing_factor_python_makes_of_it() {
        for (way, number, alpha) in [
            (Decay::Com, 0.0, 1.0),
            (Decay::Com, -0.0, 1.0),
            (Decay::Com, 0.5, 0.666_666_666_666_666_6),
            (Decay::Com, 1.0, 0.5),
            (Decay::Com, 2.0, 0.333_333_333_333_333_3),
            (Decay::Com, 3.0, 0.25),
            (Decay::Com, 2.5, 0.285_714_285_714_285_7),
            (Decay::Com, 100.0, 0.009_900_990_099_009_901),
            (Decay::Com, 5e-324, 1.0),
            (Decay::Com, 1e308, 1e-308),
            (Decay::Span, 1.0, 1.0),
            (Decay::Span, 2.0, 0.666_666_666_666_666_6),
            (Decay::Span, 3.0, 0.5),
            (Decay::Span, 2.5, 0.571_428_571_428_571_4),
            (Decay::Span, 100.0, 0.019_801_980_198_019_802),
            (Decay::Span, 1e308, 2e-308),
            (Decay::HalfLife, 0.5, 0.75),
            (Decay::HalfLife, 1.0, 0.5),
            (Decay::HalfLife, 2.0, 0.292_893_218_813_452_4),
            (Decay::HalfLife, 3.0, 0.206_299_474_015_900_2),
            (Decay::HalfLife, 2.5, 0.242_141_716_744_800_9),
            (Decay::HalfLife, 100.0, 0.006_907_504_562_964_073),
            (Decay::HalfLife, 5e-324, 1.0),
            (Decay::HalfLife, 1e308, 0.0),
            (Decay::Alpha, 0.5, 0.5),
            (Decay::Alpha, 1.0, 1.0),
            (Decay::Alpha, 5e-324, 5e-324),
        ] {
            assert_eq!(way.alpha(number), Ok(alpha), "{way:?} {number:?}");
        }
    }

    /// The refusals of `_prepare_alpha`, in the words Python gave them.
    #[test]
    fn a_decay_outside_its_range_is_refused_in_python_words() {
        for (way, number, said) in [
            (Decay::Com, -1.0, "require `com` >= 0 (found -1.0)"),
            (Decay::Span, 0.0, "require `span` >= 1 (found 0.0)"),
            (Decay::Span, -0.0, "require `span` >= 1 (found -0.0)"),
            (Decay::Span, 0.5, "require `span` >= 1 (found 0.5)"),
            (Decay::Span, 5e-324, "require `span` >= 1 (found 5e-324)"),
            (
                Decay::Span,
                0.999_999_9,
                "require `span` >= 1 (found 0.9999999)",
            ),
            (Decay::HalfLife, 0.0, "require `half_life` > 0 (found 0.0)"),
            (
                Decay::HalfLife,
                -0.0,
                "require `half_life` > 0 (found -0.0)",
            ),
            (
                Decay::HalfLife,
                -1.0,
                "require `half_life` > 0 (found -1.0)",
            ),
            (Decay::Alpha, 0.0, "require 0 < `alpha` <= 1 (found 0.0)"),
            (Decay::Alpha, 2.0, "require 0 < `alpha` <= 1 (found 2.0)"),
            (
                Decay::Alpha,
                1e308,
                "require 0 < `alpha` <= 1 (found 1e+308)",
            ),
            (
                Decay::Alpha,
                1.000_000_000_000_000_2,
                "require 0 < `alpha` <= 1 (found 1.0000000000000002)",
            ),
        ] {
            assert_eq!(
                way.alpha(number),
                Err(said.to_owned()),
                "{way:?} {number:?}"
            );
        }
    }

    #[test]
    fn exactly_one_decay_is_given_in_python_words() {
        assert_eq!(
            alpha_of(&[]),
            Err("one of `com`, `span`, `half_life`, or `alpha` must be set".to_owned())
        );
        assert_eq!(
            alpha_of(&[(Decay::Com, 1.0), (Decay::Span, 2.0)]),
            Err(
                "parameters `com`, `span`, `half_life`, and `alpha` are mutually exclusive"
                    .to_owned()
            )
        );
        assert_eq!(alpha_of(&[(Decay::Com, 1.0)]), Ok(0.5));
    }
}
