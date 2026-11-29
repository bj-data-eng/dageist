//! The authored spelling of a floating-point number.

/// `number` as Python's `repr` writes it: the shortest digits that read back
/// as the same number, with a fraction or an exponent so that it is a float,
/// and an exponent only where the number is below 1e-4 or from 1e16 on.
#[must_use]
pub fn format_float(number: f64) -> String {
    if number == 0.0 {
        return if number.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .unwrap_or((scientific.as_str(), "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exponent: i32 = exponent.parse().unwrap_or(0);
    // The number is 0.DIGITS times ten to this power.
    let point = exponent + 1;
    let length = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    let body = if (-3..=16).contains(&point) {
        if point <= 0 {
            format!(
                "0.{}{digits}",
                "0".repeat(usize::try_from(-point).unwrap_or(0))
            )
        } else if point >= length {
            format!(
                "{digits}{}.0",
                "0".repeat(usize::try_from(point - length).unwrap_or(0))
            )
        } else {
            let (whole, fraction) = digits.split_at(usize::try_from(point).unwrap_or(0));
            format!("{whole}.{fraction}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let fraction = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };
        let power = exponent;
        format!(
            "{first}{fraction}e{}{:02}",
            if power < 0 { '-' } else { '+' },
            power.abs()
        )
    };
    format!("{sign}{body}")
}

#[cfg(test)]
mod tests {
    use super::format_float;

    #[test]
    fn authored_float_spelling_keeps_fraction_sign_and_exponent_boundaries() {
        for (value, expected) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
        ] {
            assert_eq!(format_float(value), expected);
        }
    }
}
