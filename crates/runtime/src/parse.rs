//! Number parsing from strings: ECMAScript StringToNumber, `parseFloat` and `parseInt` without a radix.

/// StrWhiteSpaceChar: WhiteSpace and LineTerminator.
fn is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\u{B}' | '\u{C}' | ' ' | '\u{A0}' | '\u{FEFF}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\n'
                | '\r'
                | '\u{2028}'
                | '\u{2029}'
    )
}

/// ECMAScript StringToNumber.
pub fn string_to_number(text: &str) -> f64 {
    let text = text.trim_matches(is_whitespace);
    if text.is_empty() {
        return 0.0;
    }
    if let Some((radix, digits)) = radix_prefix(text) {
        let valid = !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix));
        return if valid {
            power_of_two_radix_value(digits, radix)
        } else {
            f64::NAN
        };
    }
    let (sign, unsigned) = split_sign(text);
    if unsigned == "Infinity" {
        return sign * f64::INFINITY;
    }
    if !unsigned.is_empty() && decimal_length(unsigned) == unsigned.len() {
        sign * parse_decimal(unsigned)
    } else {
        f64::NAN
    }
}

/// `parseFloat`: the longest decimal literal after leading whitespace, or NaN.
pub fn parse_float(text: &str) -> f64 {
    let (sign, unsigned) = split_sign(text.trim_start_matches(is_whitespace));
    if unsigned.starts_with("Infinity") {
        return sign * f64::INFINITY;
    }
    match decimal_length(unsigned) {
        0 => f64::NAN,
        length => sign * parse_decimal(&unsigned[..length]),
    }
}

/// `parseInt` without a radix: hexadecimal after `0x` or `0X`, otherwise decimal digits.
pub fn parse_int(text: &str) -> f64 {
    let (sign, unsigned) = split_sign(text.trim_start_matches(is_whitespace));
    let (radix, rest) = match unsigned.get(..2) {
        Some("0x" | "0X") => (16, &unsigned[2..]),
        _ => (10, unsigned),
    };
    let length = rest
        .find(|c: char| !c.is_digit(radix))
        .unwrap_or(rest.len());
    let digits = &rest[..length];
    if digits.is_empty() {
        return f64::NAN;
    }
    sign * if radix == 16 {
        power_of_two_radix_value(digits, radix)
    } else {
        parse_decimal(digits)
    }
}

fn split_sign(text: &str) -> (f64, &str) {
    if let Some(rest) = text.strip_prefix('-') {
        (-1.0, rest)
    } else {
        (1.0, text.strip_prefix('+').unwrap_or(text))
    }
}

fn radix_prefix(text: &str) -> Option<(u32, &str)> {
    let radix = match text.get(..2)? {
        "0x" | "0X" => 16,
        "0o" | "0O" => 8,
        "0b" | "0B" => 2,
        _ => return None,
    };
    Some((radix, &text[2..]))
}

/// The length of the longest prefix that is a StrUnsignedDecimalLiteral other than `Infinity`, or 0.
fn decimal_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits_from = |start: usize| {
        bytes[start..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let whole = digits_from(0);
    let mut end = whole;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        fraction = digits_from(end + 1);
        end += 1 + fraction;
    }
    if whole == 0 && fraction == 0 {
        return 0;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let exponent = digits_from(end + 1 + sign);
        if exponent > 0 {
            end += 1 + sign + exponent;
        }
    }
    end
}

/// `text` is a decimal literal without sign, which Rust parses with correct rounding.
fn parse_decimal(text: &str) -> f64 {
    text.parse()
        .expect("a StrUnsignedDecimalLiteral is a valid Rust float")
}

/// The value of digits in radix 2, 8 or 16, rounded to the nearest double.
fn power_of_two_radix_value(digits: &str, radix: u32) -> f64 {
    let bits = radix.trailing_zeros();
    let mut value: u128 = 0;
    let mut dropped_bits: i32 = 0;
    let mut dropped_nonzero = false;
    for digit in digits.chars() {
        let digit = digit
            .to_digit(radix)
            .expect("digits are valid in the radix");
        if value.leading_zeros() >= bits {
            value = value << bits | u128::from(digit);
        } else {
            dropped_bits += bits as i32;
            dropped_nonzero |= digit != 0;
        }
    }
    // `value` then holds over 120 significant bits, so a set lowest bit only breaks ties in rounding to 53 bits.
    let rounded = (value | u128::from(dropped_nonzero)) as f64;
    rounded * 2f64.powi(dropped_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn assert_number(actual: f64, expected: f64) {
        assert_eq!(
            actual.to_bits(),
            expected.to_bits(),
            "{actual} != {expected}"
        );
    }

    #[test]
    fn string_to_number_reads_decimal_literals() {
        assert_number(string_to_number("42"), 42.0);
        assert_number(string_to_number("-1.5"), -1.5);
        assert_number(string_to_number("+.5"), 0.5);
        assert_number(string_to_number("5."), 5.0);
        assert_number(string_to_number("1e3"), 1000.0);
        assert_number(string_to_number("1E-2"), 0.01);
        assert_number(string_to_number("-0"), -0.0);
        assert_number(string_to_number("007"), 7.0);
        assert_number(string_to_number("1e400"), f64::INFINITY);
        assert_number(string_to_number("0.1"), 0.1);
    }

    #[test]
    fn string_to_number_trims_whitespace_and_line_terminators() {
        assert_number(
            string_to_number(" \t\n12\r\u{A0}\u{FEFF}\u{2028}\u{3000}"),
            12.0,
        );
        assert_number(string_to_number(""), 0.0);
        assert_number(string_to_number(" \n "), 0.0);
        assert!(string_to_number("\u{85}1").is_nan());
    }

    #[test]
    fn string_to_number_reads_infinity_only_with_exact_spelling() {
        assert_number(string_to_number("Infinity"), f64::INFINITY);
        assert_number(string_to_number("+Infinity"), f64::INFINITY);
        assert_number(string_to_number("-Infinity"), f64::NEG_INFINITY);
        for text in ["infinity", "inf", "NaN", "nan", "INFINITY"] {
            assert!(string_to_number(text).is_nan(), "{text}");
        }
    }

    #[test]
    fn string_to_number_reads_radix_prefixes_without_sign() {
        assert_number(string_to_number("0x1F"), 31.0);
        assert_number(string_to_number("0XfF"), 255.0);
        assert_number(string_to_number("0o17"), 15.0);
        assert_number(string_to_number("0b101"), 5.0);
        for text in ["-0x1", "+0x1", "0x", "0b2", "0o8", "0xg", "0x1.5"] {
            assert!(string_to_number(text).is_nan(), "{text}");
        }
    }

    #[test]
    fn string_to_number_rejects_everything_else() {
        for text in [
            ".", "e5", "1e", "1e+", "1 2", "12px", "--1", "+-1", "1_000", "0x_1", "١",
        ] {
            assert!(string_to_number(text).is_nan(), "{text}");
        }
    }

    #[test]
    fn large_hexadecimal_values_round_to_nearest() {
        assert_number(
            string_to_number("0x20000000000001"),
            9_007_199_254_740_992.0,
        );
        assert_number(
            string_to_number("0x20000000000003"),
            9_007_199_254_740_996.0,
        );
        let beyond_u128 = format!("0x1{}", "0".repeat(40));
        assert_number(string_to_number(&beyond_u128), 2f64.powi(160));
        let tie_above = format!("0x20000000000001{}1", "0".repeat(30));
        assert_number(
            string_to_number(&tie_above),
            9_007_199_254_740_994.0 * 2f64.powi(124),
        );
        assert_number(
            string_to_number(&format!("0x{}", "f".repeat(300))),
            f64::INFINITY,
        );
    }

    #[test]
    fn parse_float_reads_the_longest_decimal_prefix() {
        assert_number(parse_float("  -1.5e3xyz"), -1500.0);
        assert_number(parse_float(".5e1"), 5.0);
        assert_number(parse_float("Infinityx"), f64::INFINITY);
        assert_number(parse_float("-Infinity"), f64::NEG_INFINITY);
        assert_number(parse_float("1e"), 1.0);
        assert_number(parse_float("0x10"), 0.0);
        assert!(parse_float("x1").is_nan());
        assert!(parse_float("").is_nan());
    }

    #[test]
    fn parse_int_reads_leading_digits() {
        assert_number(parse_int("  0x1F"), 31.0);
        assert_number(parse_int("12.5"), 12.0);
        assert_number(parse_int("1e3"), 1.0);
        assert_number(parse_int("-0"), -0.0);
        assert_number(parse_int("0b11"), 0.0);
        assert_number(parse_int("-0x10"), -16.0);
        assert!(parse_int("0x").is_nan());
        assert!(parse_int("abc").is_nan());
        assert!(parse_int("Infinity").is_nan());
    }
}
