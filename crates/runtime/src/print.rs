use std::fmt::Write;

use crate::value::{Kind, Value};

/// ECMAScript Number::toString with radix 10.
pub fn number_to_string(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_owned();
    }
    if number == 0.0 {
        return "0".to_owned();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_owned();
    }
    let mut text = String::new();
    if number < 0.0 {
        text.push('-');
    }
    // `{:e}` prints the shortest digits that round-trip, as Number::toString requires.
    let scientific = format!("{:e}", number.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` always prints an exponent");
    let digits = mantissa.replace('.', "");
    let exponent: i32 = exponent.parse().expect("`{:e}` prints an integer exponent");
    let count = digits.len() as i32;
    let point = exponent + 1;
    if count <= point && point <= 21 {
        text.push_str(&digits);
        text.extend(std::iter::repeat_n('0', (point - count) as usize));
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(point as usize);
        let _ = write!(text, "{whole}.{fraction}");
    } else if -6 < point && point <= 0 {
        text.push_str("0.");
        text.extend(std::iter::repeat_n('0', point.unsigned_abs() as usize));
        text.push_str(&digits);
    } else {
        let (first, rest) = digits.split_at(1);
        text.push_str(first);
        if !rest.is_empty() {
            let _ = write!(text, ".{rest}");
        }
        let sign = if exponent < 0 { '-' } else { '+' };
        let _ = write!(text, "e{sign}{}", exponent.unsigned_abs());
    }
    text
}

/// The text `console.log` prints for a value. Unlike ToString, negative zero prints as `-0`, as in Node.
pub fn inspect(value: Value) -> String {
    match value.kind() {
        Kind::Undefined => "undefined".to_owned(),
        Kind::Null => "null".to_owned(),
        Kind::Boolean(value) => value.to_string(),
        Kind::Int32(value) => value.to_string(),
        Kind::Double(value) if value == 0.0 && value.is_sign_negative() => "-0".to_owned(),
        Kind::Double(value) => number_to_string(value),
        Kind::HeapPointer(_) => "[object]".to_owned(),
    }
}

/// The line `console.log` prints for its arguments, including the line break.
pub fn console_log_line(values: &[Value]) -> String {
    let mut line = values
        .iter()
        .map(|&value| inspect(value))
        .collect::<Vec<_>>()
        .join(" ");
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn assert_prints(number: f64, expected: &str) {
        assert_eq!(number_to_string(number), expected, "{number:?}");
    }

    #[test]
    fn integers_print_without_a_fraction() {
        assert_prints(0.0, "0");
        assert_prints(3.0, "3");
        assert_prints(-42.0, "-42");
        assert_prints(2_147_483_648.0, "2147483648");
        assert_prints(9_007_199_254_740_993.0, "9007199254740992");
        assert_prints(1e20, "100000000000000000000");
        assert_prints(123_456_789_012_345_680_000.0, "123456789012345680000");
    }

    #[test]
    fn large_numbers_switch_to_exponent_notation_at_1e21() {
        assert_prints(1e21, "1e+21");
        assert_prints(1.5e21, "1.5e+21");
        assert_prints(-1e21, "-1e+21");
        assert_prints(f64::MAX, "1.7976931348623157e+308");
    }

    #[test]
    fn fractions_print_the_shortest_round_trip_digits() {
        assert_prints(0.5, "0.5");
        assert_prints(-1.5, "-1.5");
        assert_prints(0.1 + 0.2, "0.30000000000000004");
        assert_prints(1.0 / 3.0, "0.3333333333333333");
        assert_prints(123.456, "123.456");
        assert_prints(0.000001, "0.000001");
        assert_prints(0.000_001_5, "0.0000015");
    }

    #[test]
    fn small_numbers_switch_to_exponent_notation_below_1e_minus_6() {
        assert_prints(1e-7, "1e-7");
        assert_prints(1.5e-7, "1.5e-7");
        assert_prints(-1.25e-10, "-1.25e-10");
        assert_prints(5e-324, "5e-324");
    }

    #[test]
    fn special_values_print_their_names() {
        assert_prints(f64::NAN, "NaN");
        assert_prints(f64::INFINITY, "Infinity");
        assert_prints(f64::NEG_INFINITY, "-Infinity");
        assert_prints(-0.0, "0");
    }

    #[test]
    fn console_log_prints_negative_zero_with_its_sign() {
        assert_eq!(inspect(Value::from_f64(-0.0)), "-0");
        assert_eq!(inspect(Value::from_f64(0.0)), "0");
        assert_eq!(inspect(Value::from_i32(0)), "0");
    }

    #[test]
    fn console_log_prints_every_value_kind() {
        assert_eq!(inspect(Value::UNDEFINED), "undefined");
        assert_eq!(inspect(Value::NULL), "null");
        assert_eq!(inspect(Value::TRUE), "true");
        assert_eq!(inspect(Value::FALSE), "false");
        assert_eq!(inspect(Value::from_i32(-7)), "-7");
        assert_eq!(inspect(Value::from_f64(2.5)), "2.5");
        assert_eq!(inspect(Value::from_f64(f64::NAN)), "NaN");
    }

    #[test]
    fn console_log_separates_arguments_with_a_space() {
        assert_eq!(console_log_line(&[]), "\n");
        assert_eq!(
            console_log_line(&[Value::from_i32(1), Value::NULL, Value::TRUE]),
            "1 null true\n"
        );
    }
}
