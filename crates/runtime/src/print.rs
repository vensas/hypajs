use std::fmt::Write;

use crate::convert::{to_number, to_string};
use crate::parse::{parse_float, parse_int};
use crate::string::JsString;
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

const PERCENT: u16 = b'%' as u16;

/// The text Node's `util.inspect` gives for a value. Unlike ToString, negative zero prints as `-0`, and strings are
/// quoted.
pub fn inspect(value: Value) -> String {
    String::from_utf16_lossy(&inspect_units(value))
}

fn inspect_units(value: Value) -> Vec<u16> {
    let text = match value.kind() {
        Kind::Undefined => "undefined".to_owned(),
        Kind::Null => "null".to_owned(),
        Kind::Boolean(value) => value.to_string(),
        Kind::Int32(value) => value.to_string(),
        Kind::Double(value) => format_number(value),
        Kind::String(string) => return inspect_string(string),
        Kind::HeapPointer(_) => match value.as_function() {
            Some(function) if function.name().is_empty() => "[Function (anonymous)]".to_owned(),
            Some(function) => {
                let mut units: Vec<u16> = "[Function: ".encode_utf16().collect();
                units.extend(function.name().code_units());
                units.push(u16::from(b']'));
                return units;
            }
            None => "[object]".to_owned(),
        },
    };
    text.encode_utf16().collect()
}

fn format_number(number: f64) -> String {
    if number == 0.0 && number.is_sign_negative() {
        "-0".to_owned()
    } else {
        number_to_string(number)
    }
}

fn contains(units: &[u16], needle: &str) -> bool {
    let needle: Vec<u16> = needle.encode_utf16().collect();
    units.windows(needle.len()).any(|window| window == needle)
}

/// Appends `units` to `quoted`, replacing each unit `escape` returns text for. A surrogate pair is never escaped;
/// a lone surrogate is passed to `escape`.
fn push_escaped(quoted: &mut Vec<u16>, units: &[u16], escape: impl Fn(u16) -> Option<String>) {
    let mut index = 0;
    while let Some(&unit) = units.get(index) {
        let is_pair = (0xD800..0xDC00).contains(&unit)
            && units
                .get(index + 1)
                .is_some_and(|next| (0xDC00..0xE000).contains(next));
        if is_pair {
            quoted.extend_from_slice(&units[index..index + 2]);
            index += 2;
            continue;
        }
        match escape(unit) {
            Some(text) => quoted.extend(text.encode_utf16()),
            None => quoted.push(unit),
        }
        index += 1;
    }
}

/// A string quoted as `util.inspect` quotes it: in single quotes, unless the text contains one and lacks double
/// quotes (then double quotes) or lacks backticks and `${` (then backticks).
fn inspect_string(string: JsString) -> Vec<u16> {
    let units: Vec<u16> = string.code_units().collect();
    let quote = if !contains(&units, "'") {
        b'\''
    } else if !contains(&units, "\"") {
        b'"'
    } else if !contains(&units, "`") && !contains(&units, "${") {
        b'`'
    } else {
        b'\''
    };
    let mut quoted = vec![u16::from(quote)];
    push_escaped(&mut quoted, &units, |unit| match unit {
        0x08 => Some("\\b".to_owned()),
        0x09 => Some("\\t".to_owned()),
        0x0A => Some("\\n".to_owned()),
        0x0C => Some("\\f".to_owned()),
        0x0D => Some("\\r".to_owned()),
        0x27 if quote == b'\'' => Some("\\'".to_owned()),
        0x5C => Some("\\\\".to_owned()),
        0x00..0x20 | 0x7F..0xA0 => Some(format!("\\x{unit:02X}")),
        0xD800..0xE000 => Some(format!("\\u{unit:x}")),
        _ => None,
    });
    quoted.push(u16::from(quote));
    quoted
}

/// `JSON.stringify` of a primitive value or a function, where `undefined` and a function give `undefined`.
fn json(value: Value) -> Vec<u16> {
    if value.as_function().is_some() {
        return "undefined".encode_utf16().collect();
    }
    let string = match value.kind() {
        Kind::String(string) => string,
        Kind::Int32(_) | Kind::Double(_) => {
            let number = to_number(value);
            let text = if number.is_finite() {
                number_to_string(number)
            } else {
                "null".to_owned()
            };
            return text.encode_utf16().collect();
        }
        _ => return inspect_units(value),
    };
    let units: Vec<u16> = string.code_units().collect();
    let mut quoted = vec![u16::from(b'"')];
    push_escaped(&mut quoted, &units, |unit| match unit {
        0x08 => Some("\\b".to_owned()),
        0x09 => Some("\\t".to_owned()),
        0x0A => Some("\\n".to_owned()),
        0x0C => Some("\\f".to_owned()),
        0x0D => Some("\\r".to_owned()),
        0x22 => Some("\\\"".to_owned()),
        0x5C => Some("\\\\".to_owned()),
        0x00..0x20 | 0xD800..0xE000 => Some(format!("\\u{unit:04x}")),
        _ => None,
    });
    quoted.push(u16::from(b'"'));
    quoted
}

/// The text of the format specifier `%<specifier>` for `value`, or `None` when it is not a specifier.
fn format_specifier(specifier: u16, value: Value) -> Option<Vec<u16>> {
    let number = |number: f64| format_number(number).encode_utf16().collect();
    let text = |value: Value| to_string(value).to_string_lossy();
    Some(match u8::try_from(specifier).ok()? {
        b's' => match value.kind() {
            Kind::String(_) | Kind::Undefined | Kind::Null | Kind::Boolean(_) => {
                to_string(value).code_units().collect()
            }
            Kind::HeapPointer(_) if value.as_function().is_some() => {
                to_string(value).code_units().collect()
            }
            _ => inspect_units(value),
        },
        b'd' => number(to_number(value)),
        b'i' => number(parse_int(&text(value))),
        b'f' => number(parse_float(&text(value))),
        b'j' => json(value),
        b'o' | b'O' => inspect_units(value),
        b'c' => Vec::new(),
        _ => return None,
    })
}

/// The line `console.log` prints for its arguments, including the line break. It follows Node's `util.format`:
/// when there is more than one argument, a first string argument is a format string; strings print unquoted.
pub fn console_log_line(values: &[Value]) -> String {
    let mut line: Vec<u16> = Vec::new();
    let mut next = 0;
    let mut separate = false;
    if let [first, _, ..] = values
        && let Kind::String(format) = first.kind()
    {
        let units: Vec<u16> = format.code_units().collect();
        let mut copied = 0;
        let mut index = 0;
        while index + 1 < units.len() {
            if units[index] == PERCENT {
                index += 1;
                if units[index] == PERCENT {
                    line.extend_from_slice(&units[copied..index]);
                    copied = index + 1;
                } else if let Some(&argument) = values.get(next + 1)
                    && let Some(text) = format_specifier(units[index], argument)
                {
                    next += 1;
                    line.extend_from_slice(&units[copied..index - 1]);
                    line.extend(text);
                    copied = index + 1;
                }
            }
            index += 1;
        }
        if copied != 0 {
            next += 1;
            separate = true;
            line.extend_from_slice(&units[copied..]);
        }
    }
    for &value in &values[next..] {
        if separate {
            line.push(u16::from(b' '));
        }
        match value.kind() {
            Kind::String(string) => line.extend(string.code_units()),
            _ => line.extend(inspect_units(value)),
        }
        separate = true;
    }
    line.push(u16::from(b'\n'));
    String::from_utf16_lossy(&line)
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

    fn string(text: &str) -> Value {
        Value::from_string(JsString::new(text))
    }

    fn utf16(units: &[u16]) -> Value {
        Value::from_string(JsString::from_utf16(units))
    }

    #[test]
    fn console_log_prints_strings_without_quotes_in_any_position() {
        assert_eq!(console_log_line(&[string("a b")]), "a b\n");
        assert_eq!(
            console_log_line(&[Value::from_i32(1), string("%s"), Value::from_i32(2)]),
            "1 %s 2\n"
        );
        assert_eq!(
            console_log_line(&[string("\u{e9}"), string("\u{1F600}"), string("\u{100}")]),
            "\u{e9} \u{1F600} \u{100}\n"
        );
    }

    #[test]
    fn console_log_prints_lone_surrogates_as_replacement_characters() {
        assert_eq!(console_log_line(&[utf16(&[0xD800])]), "\u{FFFD}\n");
    }

    #[test]
    fn console_log_joins_surrogate_halves_from_a_format_string_and_its_argument() {
        assert_eq!(
            console_log_line(&[utf16(&[0xD83D, 0x25, 0x73]), utf16(&[0xDE00])]),
            "\u{1F600}\n"
        );
        assert_eq!(
            console_log_line(&[utf16(&[0x25, 0x73, 0xD83D]), utf16(&[0xD83D])]),
            "\u{FFFD}\u{FFFD}\n"
        );
    }

    #[test]
    fn a_single_format_string_prints_as_it_is() {
        assert_eq!(console_log_line(&[string("%%")]), "%%\n");
        assert_eq!(console_log_line(&[string("%s")]), "%s\n");
    }

    #[test]
    fn format_specifiers_follow_node() {
        assert_eq!(
            console_log_line(&[string("%%"), Value::from_i32(1)]),
            "% 1\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%s|%d|%i|%f|%j|%o|%O|%c|x"),
                string("a"),
                string("12.5"),
                string("12.5"),
                string("1.5x"),
                string("s"),
                string("s"),
                string("s"),
                string("css"),
            ]),
            "a|12.5|12|1.5|\"s\"|'s'|'s'||x\n"
        );
        assert_eq!(
            console_log_line(&[string("%d"), Value::from_f64(-0.0), string("%s")]),
            "-0 %s\n"
        );
        assert_eq!(
            console_log_line(&[string("%s"), Value::from_f64(-0.0)]),
            "-0\n"
        );
        assert_eq!(
            console_log_line(&[string("%x"), Value::from_i32(1)]),
            "%x 1\n"
        );
        assert_eq!(
            console_log_line(&[string("a%"), Value::from_i32(1)]),
            "a% 1\n"
        );
        assert_eq!(
            console_log_line(&[string("%d %d"), Value::from_i32(1)]),
            "1 %d\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%s %s %s %s"),
                Value::NULL,
                Value::UNDEFINED,
                Value::TRUE,
                Value::from_f64(1.5)
            ]),
            "null undefined true 1.5\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%j %j %j"),
                Value::from_f64(f64::NAN),
                Value::from_f64(-0.0),
                Value::UNDEFINED
            ]),
            "null 0 undefined\n"
        );
        assert_eq!(
            console_log_line(&[
                string("%i|%f|%d"),
                string("  0x1F"),
                string("  -1.5e3xyz"),
                string(" 12 ")
            ]),
            "31|-1500|12\n"
        );
    }

    #[test]
    fn inspect_quotes_strings_like_node() {
        assert_eq!(inspect(string("s")), "'s'");
        assert_eq!(inspect(string("it's")), "\"it's\"");
        assert_eq!(inspect(string("a\"b'c")), "`a\"b'c`");
        assert_eq!(inspect(string("it's \"q\" `b`")), "'it\\'s \"q\" `b`'");
        assert_eq!(inspect(string("it's \"q\" ${b}")), "'it\\'s \"q\" ${b}'");
        assert_eq!(
            inspect(utf16(&[
                0x61, 0x0A, 0x09, 0x01, 0x7F, 0x85, 0xD800, 0x62, 0x5C, 0xD83D, 0xDE00
            ])),
            "'a\\n\\t\\x01\\x7F\\x85\\ud800b\\\\\u{1F600}'"
        );
    }

    #[test]
    fn json_quotes_strings_like_json_stringify() {
        assert_eq!(
            console_log_line(&[
                string("%j"),
                utf16(&[0x61, 0x01, 0x22, 0x5C, 0xD800, 0x2028])
            ]),
            "\"a\\u0001\\\"\\\\\\ud800\u{2028}\"\n"
        );
    }

    unsafe extern "C" fn no_code(_: Value, _: *const Value, _: usize) -> Value {
        Value::UNDEFINED
    }

    fn function(name: &str, source: &str) -> Value {
        crate::function::Function::new(no_code, JsString::new(name), 0, JsString::new(source))
            .as_value()
    }

    #[test]
    fn functions_print_like_node() {
        let named = function("f\u{e9}", "function f\u{e9}() {}");
        let anonymous = function("", "() => 1");

        assert_eq!(inspect(named), "[Function: f\u{e9}]");
        assert_eq!(inspect(anonymous), "[Function (anonymous)]");
        assert_eq!(
            console_log_line(&[named, anonymous]),
            "[Function: f\u{e9}] [Function (anonymous)]\n"
        );
        assert_eq!(
            console_log_line(&[string("%s|%j|%d"), anonymous, anonymous, anonymous]),
            "() => 1|undefined|NaN\n"
        );
    }

    #[test]
    fn object_specifiers_print_a_function_without_its_properties() {
        let anonymous = function("", "() => 1");

        assert_eq!(
            console_log_line(&[string("%o %O"), anonymous, anonymous]),
            "[Function (anonymous)] [Function (anonymous)]\n"
        );
    }
}
