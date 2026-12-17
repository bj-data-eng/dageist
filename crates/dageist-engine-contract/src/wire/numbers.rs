//! Canonical integer strings and fixed-width hexadecimal bits.

use std::{fmt::Display, str::FromStr};

use super::model::ModelError;

pub(super) fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut string = String::with_capacity(2 * bytes.len());
    for &byte in bytes {
        string.push(char::from(DIGITS[usize::from(byte >> 4)]));
        string.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    string
}

const fn hex_digit(digit: u8) -> Option<u8> {
    match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    }
}

pub(super) fn decode_hex<const N: usize>(
    field: &'static str,
    string: &str,
) -> Result<[u8; N], ModelError> {
    let invalid = || {
        ModelError::invalid(
            field,
            format!("expected {} lowercase hexadecimal digits", 2 * N),
        )
    };
    if string.len() != 2 * N {
        return Err(invalid());
    }
    let mut output = [0; N];
    for (byte, digits) in output.iter_mut().zip(string.as_bytes().as_chunks::<2>().0) {
        let high = hex_digit(digits[0]).ok_or_else(invalid)?;
        let low = hex_digit(digits[1]).ok_or_else(invalid)?;
        *byte = (high << 4) | low;
    }
    Ok(output)
}

pub(super) fn decode_decimal<T: FromStr + Display>(
    field: &'static str,
    string: &str,
) -> Result<T, ModelError> {
    let invalid = || ModelError::invalid(field, "expected a canonical decimal integer in range");
    let value: T = string.parse().map_err(|_| invalid())?;
    if value.to_string() != string {
        return Err(invalid());
    }
    Ok(value)
}
