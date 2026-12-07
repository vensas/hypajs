use std::cmp::Ordering;

use crate::convert::{to_number, to_string};
use crate::error::JsError;
use crate::string::JsString;
use crate::value::{Kind, Value};

fn int32_operands(left: Value, right: Value) -> Option<(i32, i32)> {
    match (left.kind(), right.kind()) {
        (Kind::Int32(left), Kind::Int32(right)) => Some((left, right)),
        _ => None,
    }
}

fn double_result(left: Value, right: Value, operation: fn(f64, f64) -> f64) -> Value {
    Value::from_f64(operation(to_number(left), to_number(right)))
}

/// ECMAScript ToPrimitive for the objects that exist: a function converts to its source text.
fn to_primitive(value: Value) -> Value {
    match value.as_function() {
        Some(function) => Value::from_string(function.source()),
        None => value,
    }
}

/// A concatenation beyond the maximum string length throws a RangeError.
pub fn add(left: Value, right: Value) -> Result<Value, JsError> {
    let (left, right) = (to_primitive(left), to_primitive(right));
    if let Some(sum) = int32_operands(left, right).and_then(|(left, right)| left.checked_add(right))
    {
        return Ok(Value::from_i32(sum));
    }
    if matches!(left.kind(), Kind::String(_)) || matches!(right.kind(), Kind::String(_)) {
        return to_string(left)
            .concat(to_string(right))
            .map(Value::from_string);
    }
    Ok(double_result(left, right, |left, right| left + right))
}

pub fn sub(left: Value, right: Value) -> Value {
    int32_operands(left, right)
        .and_then(|(left, right)| left.checked_sub(right))
        .map_or_else(
            || double_result(left, right, |left, right| left - right),
            Value::from_i32,
        )
}

pub fn mul(left: Value, right: Value) -> Value {
    int32_operands(left, right)
        .and_then(|(left, right)| {
            let is_negative_zero = (left == 0 && right < 0) || (right == 0 && left < 0);
            left.checked_mul(right).filter(|_| !is_negative_zero)
        })
        .map_or_else(
            || double_result(left, right, |left, right| left * right),
            Value::from_i32,
        )
}

pub fn div(left: Value, right: Value) -> Value {
    int32_operands(left, right)
        .and_then(|(left, right)| {
            let is_exact = left.checked_rem(right) == Some(0);
            let is_negative_zero = left == 0 && right < 0;
            left.checked_div(right)
                .filter(|_| is_exact && !is_negative_zero)
        })
        .map_or_else(
            || double_result(left, right, |left, right| left / right),
            Value::from_i32,
        )
}

pub fn rem(left: Value, right: Value) -> Value {
    int32_operands(left, right)
        .and_then(|(left, right)| {
            left.checked_rem(right)
                .filter(|&remainder| remainder != 0 || left >= 0)
        })
        .map_or_else(
            || double_result(left, right, |left, right| left % right),
            Value::from_i32,
        )
}

pub fn neg(value: Value) -> Value {
    match value.kind() {
        Kind::Int32(number) if number != 0 => number.checked_neg().map(Value::from_i32),
        _ => None,
    }
    .unwrap_or_else(|| Value::from_f64(-to_number(value)))
}

pub fn strict_equals(left: Value, right: Value) -> bool {
    match (left.kind(), right.kind()) {
        (Kind::Undefined, Kind::Undefined) | (Kind::Null, Kind::Null) => true,
        (Kind::Boolean(left), Kind::Boolean(right)) => left == right,
        (Kind::HeapPointer(left), Kind::HeapPointer(right)) => left == right,
        (Kind::String(left), Kind::String(right)) => left.text_eq(right),
        (Kind::Int32(_) | Kind::Double(_), Kind::Int32(_) | Kind::Double(_)) => {
            to_number(left) == to_number(right)
        }
        _ => false,
    }
}

/// Two heap pointers are equal when they are the same pointer. A function compared with a string, number or boolean
/// compares as its source text; any other heap pointer never equals a value of another kind. Two strings compare
/// their text; any other mix of strings, numbers and booleans compares the operands' ToNumber.
pub fn loose_equals(left: Value, right: Value) -> bool {
    match (left.kind(), right.kind()) {
        (Kind::Undefined | Kind::Null, Kind::Undefined | Kind::Null) => true,
        (Kind::Undefined | Kind::Null, _) | (_, Kind::Undefined | Kind::Null) => false,
        (Kind::HeapPointer(left), Kind::HeapPointer(right)) => left == right,
        (Kind::HeapPointer(_), _) if left.as_function().is_some() => {
            loose_equals(to_primitive(left), right)
        }
        (_, Kind::HeapPointer(_)) if right.as_function().is_some() => {
            loose_equals(left, to_primitive(right))
        }
        (Kind::HeapPointer(_), _) | (_, Kind::HeapPointer(_)) => false,
        (Kind::String(left), Kind::String(right)) => left.text_eq(right),
        _ => to_number(left) == to_number(right),
    }
}

/// ECMAScript IsLessThan: code units for two strings, otherwise numbers. `None` stands for undefined (NaN).
fn compare(left: Value, right: Value) -> Option<Ordering> {
    let (left, right) = (to_primitive(left), to_primitive(right));
    match (left.kind(), right.kind()) {
        (Kind::String(left), Kind::String(right)) => Some(left.compare(right)),
        _ => to_number(left).partial_cmp(&to_number(right)),
    }
}

pub fn less_than(left: Value, right: Value) -> bool {
    compare(left, right) == Some(Ordering::Less)
}

pub fn less_equal(left: Value, right: Value) -> bool {
    matches!(compare(left, right), Some(Ordering::Less | Ordering::Equal))
}

pub fn greater_than(left: Value, right: Value) -> bool {
    compare(left, right) == Some(Ordering::Greater)
}

pub fn greater_equal(left: Value, right: Value) -> bool {
    matches!(
        compare(left, right),
        Some(Ordering::Greater | Ordering::Equal)
    )
}

/// Reads `object[key]`. Strings have `length` and their code units at integer indices, functions have `length` and
/// `name`; every other property reads as `undefined`, because the prototypes do not exist yet.
pub fn get_property(object: Value, key: Value) -> Result<Value, JsError> {
    match object.kind() {
        Kind::Undefined | Kind::Null => Err(JsError::TypeError(format!(
            "Cannot read properties of {} (reading '{}')",
            to_string(object).to_string_lossy(),
            to_string(key).to_string_lossy()
        ))),
        Kind::String(string) => Ok(string_property(string, key)),
        Kind::HeapPointer(_) => {
            Ok(object
                .as_function()
                .map_or(Value::UNDEFINED, |function| match key.as_string() {
                    Some(key) if key.eq_ascii("length") => {
                        Value::from_i32(i32::try_from(function.length()).unwrap_or(i32::MAX))
                    }
                    Some(key) if key.eq_ascii("name") => Value::from_string(function.name()),
                    _ => Value::UNDEFINED,
                }))
        }
        _ => Ok(Value::UNDEFINED),
    }
}

fn string_property(string: JsString, key: Value) -> Value {
    let index = match key.kind() {
        Kind::Int32(index) => usize::try_from(index).ok(),
        Kind::Double(number) if number.fract() == 0.0 && number >= 0.0 => {
            Some(number as usize).filter(|&index| (index as f64) == number)
        }
        Kind::String(key) if key.eq_ascii("length") => {
            let length = i32::try_from(string.len()).expect("string lengths fit i32");
            return Value::from_i32(length);
        }
        Kind::String(key) => array_index(key),
        _ => None,
    };
    index
        .and_then(|index| string.code_unit(index))
        .map_or(Value::UNDEFINED, |unit| {
            Value::from_string(JsString::from_utf16(&[unit]))
        })
}

/// The index a canonical numeric key names: decimal digits without a leading zero, as `String(index)` prints.
fn array_index(key: JsString) -> Option<usize> {
    let mut digits = key.code_units();
    let first = digits.next()?;
    if first == u16::from(b'0') {
        return (key.len() == 1).then_some(0);
    }
    let mut index: usize = 0;
    for unit in std::iter::once(first).chain(digits) {
        let digit = char::from_u32(u32::from(unit))?.to_digit(10)?;
        index = index.checked_mul(10)?.checked_add(digit as usize)?;
    }
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::Function;
    use crate::object::{ObjectHeader, ObjectKind};

    const NAN: f64 = f64::NAN;
    const INFINITY: f64 = f64::INFINITY;

    fn int(value: i32) -> Value {
        Value::from_i32(value)
    }

    fn double(value: f64) -> Value {
        Value::from_f64(value)
    }

    fn heap_value() -> Value {
        Value::from_object(Box::leak(Box::new(ObjectHeader::new(ObjectKind::Object))))
    }

    unsafe extern "C" fn no_code(_: Value, _: *const Value, _: usize) -> Value {
        Value::UNDEFINED
    }

    fn function(name: &str, length: usize, source: &str) -> Value {
        Function::new(no_code, JsString::new(name), length, JsString::new(source)).as_value()
    }

    fn string(text: &str) -> Value {
        Value::from_string(JsString::new(text))
    }

    /// `add` that cannot fail: only a concatenation beyond the maximum length throws.
    fn add(left: Value, right: Value) -> Value {
        super::add(left, right).expect("the operands are short")
    }

    #[track_caller]
    fn assert_string(actual: Value, expected: &str) {
        let Kind::String(text) = actual.kind() else {
            panic!("expected the string {expected:?}, got {:?}", actual.kind());
        };
        assert_eq!(text.to_string_lossy(), expected);
    }

    #[track_caller]
    fn assert_int(actual: Value, expected: i32) {
        assert_eq!(actual.kind(), Kind::Int32(expected));
    }

    #[track_caller]
    fn assert_double(actual: Value, expected: f64) {
        let Kind::Double(number) = actual.kind() else {
            panic!("expected the double {expected}, got {:?}", actual.kind());
        };
        assert_eq!(number.to_bits(), expected.to_bits(), "got {number}");
    }

    #[track_caller]
    fn assert_nan(actual: Value) {
        assert!(actual.as_f64().is_some_and(f64::is_nan), "{actual:?}");
    }

    #[test]
    fn int32_arithmetic_stays_int32_without_overflow() {
        assert_int(add(int(2), int(3)), 5);
        assert_int(add(int(i32::MAX - 1), int(1)), i32::MAX);
        assert_int(sub(int(2), int(3)), -1);
        assert_int(sub(int(i32::MIN + 1), int(1)), i32::MIN);
        assert_int(mul(int(-4), int(3)), -12);
        assert_int(mul(int(0), int(3)), 0);
        assert_int(mul(int(46_341), int(46_340)), 2_147_441_940);
    }

    #[test]
    fn add_overflows_int32_to_double() {
        assert_double(add(int(i32::MAX), int(1)), 2_147_483_648.0);
        assert_double(add(int(i32::MIN), int(-1)), -2_147_483_649.0);
        assert_double(add(int(i32::MAX), int(i32::MAX)), 4_294_967_294.0);
    }

    #[test]
    fn sub_overflows_int32_to_double() {
        assert_double(sub(int(i32::MIN), int(1)), -2_147_483_649.0);
        assert_double(sub(int(i32::MAX), int(-1)), 2_147_483_648.0);
        assert_double(sub(int(0), int(i32::MIN)), 2_147_483_648.0);
    }

    #[test]
    fn mul_overflows_int32_to_double() {
        assert_double(mul(int(i32::MAX), int(2)), 4_294_967_294.0);
        assert_double(mul(int(i32::MIN), int(-1)), 2_147_483_648.0);
        assert_double(mul(int(46_341), int(46_341)), 2_147_488_281.0);
        assert_double(
            mul(int(i32::MIN), int(i32::MIN)),
            4_611_686_018_427_387_904.0,
        );
    }

    #[test]
    fn add_sub_mul_propagate_nan() {
        for operation in [add, sub, mul] {
            assert_nan(operation(double(NAN), int(1)));
            assert_nan(operation(int(1), double(NAN)));
            assert_nan(operation(double(NAN), double(NAN)));
            assert_nan(operation(Value::UNDEFINED, int(1)));
        }
        assert_nan(add(double(INFINITY), double(-INFINITY)));
        assert_nan(sub(double(INFINITY), double(INFINITY)));
        assert_nan(mul(double(INFINITY), int(0)));
        assert_nan(mul(double(-0.0), double(-INFINITY)));
    }

    #[test]
    fn add_sub_mul_handle_infinities() {
        assert_double(add(double(INFINITY), int(1)), INFINITY);
        assert_double(add(double(-INFINITY), double(-INFINITY)), -INFINITY);
        assert_double(sub(int(1), double(INFINITY)), -INFINITY);
        assert_double(sub(double(INFINITY), double(-INFINITY)), INFINITY);
        assert_double(mul(double(INFINITY), int(-2)), -INFINITY);
        assert_double(mul(double(-INFINITY), double(-INFINITY)), INFINITY);
        assert_double(add(double(f64::MAX), double(f64::MAX)), INFINITY);
        assert_double(mul(double(f64::MAX), int(-2)), -INFINITY);
    }

    #[test]
    fn add_sub_mul_keep_negative_zero() {
        assert_double(add(double(-0.0), double(-0.0)), -0.0);
        assert_double(add(double(-0.0), double(0.0)), 0.0);
        assert_double(add(double(-0.0), int(0)), 0.0);
        assert_double(sub(double(-0.0), double(0.0)), -0.0);
        assert_double(sub(double(-0.0), int(0)), -0.0);
        assert_double(sub(double(0.0), double(0.0)), 0.0);
        assert_double(mul(double(-0.0), double(1.0)), -0.0);
        assert_double(mul(double(-0.0), double(-0.0)), 0.0);
        assert_int(add(int(0), int(0)), 0);
        assert_int(sub(int(0), int(0)), 0);
    }

    #[test]
    fn int32_mul_gives_negative_zero_as_double() {
        assert_double(mul(int(0), int(-5)), -0.0);
        assert_double(mul(int(-5), int(0)), -0.0);
        assert_int(mul(int(0), int(0)), 0);
        assert_int(mul(int(0), int(5)), 0);
    }

    #[test]
    fn arithmetic_converts_operands_with_to_number() {
        assert_double(add(Value::TRUE, int(1)), 2.0);
        assert_double(add(Value::NULL, int(1)), 1.0);
        assert_double(sub(Value::TRUE, Value::FALSE), 1.0);
        assert_double(mul(Value::TRUE, double(2.5)), 2.5);
        assert_nan(sub(Value::UNDEFINED, Value::UNDEFINED));
        assert_double(add(int(1), double(0.5)), 1.5);
        assert_double(add(double(1.0), double(2.0)), 3.0);
    }

    #[test]
    fn div_gives_int32_only_for_exact_results() {
        assert_int(div(int(6), int(3)), 2);
        assert_int(div(int(-6), int(3)), -2);
        assert_int(div(int(0), int(3)), 0);
        assert_double(div(int(1), int(2)), 0.5);
        assert_double(div(int(0), int(-3)), -0.0);
        assert_double(div(int(1), int(0)), INFINITY);
        assert_double(div(int(-1), int(0)), -INFINITY);
        assert_nan(div(int(0), int(0)));
        assert_double(div(int(i32::MIN), int(-1)), 2_147_483_648.0);
        assert_double(div(double(1.0), double(-0.0)), -INFINITY);
        assert_nan(div(double(INFINITY), double(INFINITY)));
    }

    #[test]
    fn rem_takes_the_sign_of_the_dividend() {
        assert_int(rem(int(7), int(3)), 1);
        assert_int(rem(int(-7), int(3)), -1);
        assert_int(rem(int(7), int(-3)), 1);
        assert_int(rem(int(6), int(3)), 0);
        assert_double(rem(int(-6), int(3)), -0.0);
        assert_double(rem(int(i32::MIN), int(-1)), -0.0);
        assert_nan(rem(int(1), int(0)));
        assert_double(rem(double(5.5), int(2)), 1.5);
        assert_double(rem(double(-0.0), int(2)), -0.0);
        assert_double(rem(int(5), double(INFINITY)), 5.0);
        assert_nan(rem(double(INFINITY), int(2)));
    }

    #[test]
    fn neg_handles_zero_and_int32_overflow() {
        assert_int(neg(int(5)), -5);
        assert_int(neg(int(-5)), 5);
        assert_double(neg(int(0)), -0.0);
        assert_double(neg(int(i32::MIN)), 2_147_483_648.0);
        assert_double(neg(double(-0.0)), 0.0);
        assert_double(neg(double(INFINITY)), -INFINITY);
        assert_double(neg(Value::TRUE), -1.0);
        assert_double(neg(Value::NULL), -0.0);
        assert_nan(neg(double(NAN)));
        assert_nan(neg(Value::UNDEFINED));
    }

    #[test]
    fn strict_equals_matches_ecmascript() {
        assert!(strict_equals(Value::UNDEFINED, Value::UNDEFINED));
        assert!(strict_equals(Value::NULL, Value::NULL));
        assert!(!strict_equals(Value::UNDEFINED, Value::NULL));
        assert!(strict_equals(Value::TRUE, Value::TRUE));
        assert!(!strict_equals(Value::TRUE, Value::FALSE));
        assert!(!strict_equals(Value::TRUE, int(1)));
        assert!(!strict_equals(Value::FALSE, int(0)));
        assert!(!strict_equals(Value::NULL, int(0)));
        assert!(!strict_equals(Value::UNDEFINED, double(NAN)));
        assert!(strict_equals(int(1), int(1)));
        assert!(strict_equals(int(1), double(1.0)));
        assert!(strict_equals(double(1.0), int(1)));
        assert!(!strict_equals(int(1), int(2)));
        assert!(strict_equals(double(0.0), double(-0.0)));
        assert!(strict_equals(int(0), double(-0.0)));
        assert!(strict_equals(double(INFINITY), double(INFINITY)));
        assert!(!strict_equals(double(INFINITY), double(-INFINITY)));
    }

    #[test]
    fn loose_equals_matches_ecmascript() {
        assert!(loose_equals(Value::UNDEFINED, Value::UNDEFINED));
        assert!(loose_equals(Value::NULL, Value::NULL));
        assert!(loose_equals(Value::UNDEFINED, Value::NULL));
        assert!(loose_equals(Value::NULL, Value::UNDEFINED));
        for other in [Value::FALSE, Value::TRUE, int(0), double(0.0), double(NAN)] {
            assert!(!loose_equals(Value::NULL, other));
            assert!(!loose_equals(other, Value::NULL));
            assert!(!loose_equals(Value::UNDEFINED, other));
            assert!(!loose_equals(other, Value::UNDEFINED));
        }
        assert!(loose_equals(Value::TRUE, int(1)));
        assert!(loose_equals(int(1), Value::TRUE));
        assert!(loose_equals(Value::FALSE, double(-0.0)));
        assert!(!loose_equals(Value::TRUE, int(2)));
        assert!(loose_equals(Value::TRUE, Value::TRUE));
        assert!(!loose_equals(Value::TRUE, Value::FALSE));
        assert!(loose_equals(int(1), double(1.0)));
        assert!(loose_equals(double(0.0), double(-0.0)));
        assert!(!loose_equals(int(1), int(2)));
    }

    #[test]
    fn nan_never_equals_anything() {
        for other in [
            double(NAN),
            int(0),
            double(INFINITY),
            Value::UNDEFINED,
            Value::NULL,
            Value::FALSE,
        ] {
            assert!(!strict_equals(double(NAN), other));
            assert!(!strict_equals(other, double(NAN)));
            assert!(!loose_equals(double(NAN), other));
            assert!(!loose_equals(other, double(NAN)));
        }
    }

    #[test]
    fn relational_operators_match_ecmascript() {
        assert!(less_than(int(1), int(2)));
        assert!(!less_than(int(2), int(2)));
        assert!(less_equal(int(2), int(2)));
        assert!(!less_equal(int(3), int(2)));
        assert!(greater_than(int(3), int(2)));
        assert!(!greater_than(int(2), int(2)));
        assert!(greater_equal(int(2), int(2)));
        assert!(!greater_equal(int(1), int(2)));

        assert!(less_than(int(1), double(1.5)));
        assert!(greater_than(double(1.5), int(1)));
        assert!(less_than(double(-INFINITY), int(i32::MIN)));
        assert!(greater_than(double(INFINITY), double(f64::MAX)));
        assert!(!less_than(double(-0.0), double(0.0)));
        assert!(less_equal(double(0.0), double(-0.0)));
        assert!(greater_equal(double(-0.0), int(0)));

        assert!(less_than(Value::FALSE, Value::TRUE));
        assert!(less_than(Value::NULL, int(1)));
        assert!(less_equal(Value::NULL, int(0)));
        assert!(greater_equal(Value::NULL, Value::FALSE));
        assert!(greater_than(Value::TRUE, Value::NULL));
    }

    #[test]
    fn relational_operators_are_false_for_nan() {
        for operation in [less_than, less_equal, greater_than, greater_equal] {
            assert!(!operation(double(NAN), int(1)));
            assert!(!operation(int(1), double(NAN)));
            assert!(!operation(double(NAN), double(NAN)));
            assert!(!operation(Value::UNDEFINED, int(1)));
            assert!(!operation(Value::UNDEFINED, Value::UNDEFINED));
            assert!(!operation(Value::NULL, Value::UNDEFINED));
        }
    }

    #[test]
    fn heap_pointers_compare_by_identity() {
        let (first, second) = (heap_value(), heap_value());

        for equals in [strict_equals, loose_equals] {
            assert!(equals(first, first));
            assert!(!equals(first, second));
            assert!(!equals(first, Value::NULL));
            assert!(!equals(first, Value::UNDEFINED));
            assert!(!equals(int(0), first));
            assert!(!equals(first, Value::TRUE));
        }
        assert!(!less_equal(first, first));
        assert_nan(add(first, int(1)));
    }

    #[test]
    fn add_concatenates_when_either_operand_is_a_string() {
        assert_string(add(string("a"), string("b")), "ab");
        assert_string(add(string("n"), int(1)), "n1");
        assert_string(add(int(1), string("")), "1");
        assert_string(add(double(-0.0), string("")), "0");
        assert_string(add(double(1.5), string("x")), "1.5x");
        assert_string(add(Value::NULL, string("!")), "null!");
        assert_string(add(string(""), Value::UNDEFINED), "undefined");
        assert_string(add(Value::TRUE, string("")), "true");
        assert_string(
            add(string("\u{e9}"), string("\u{1F600}")),
            "\u{e9}\u{1F600}",
        );
        assert_double(add(int(1), Value::FALSE), 1.0);
    }

    #[test]
    fn strings_compare_by_text_for_equality() {
        for equals in [strict_equals, loose_equals] {
            assert!(equals(string("ab"), string("ab")));
            assert!(!equals(string("ab"), string("abc")));
            assert!(equals(string(""), string("")));
            assert!(equals(string("\u{1F600}"), string("\u{1F600}")));
        }
        assert!(!loose_equals(string("1.0"), string("1")));
    }

    #[test]
    fn strict_equality_never_converts_strings() {
        assert!(!strict_equals(string("1"), int(1)));
        assert!(!strict_equals(int(1), string("1")));
        assert!(!strict_equals(string("true"), Value::TRUE));
        assert!(!strict_equals(string("null"), Value::NULL));
    }

    #[test]
    fn loose_equality_converts_a_string_compared_with_a_number_or_boolean() {
        assert!(loose_equals(string("1"), int(1)));
        assert!(loose_equals(int(16), string(" 0x10 ")));
        assert!(loose_equals(string(""), int(0)));
        assert!(loose_equals(string("\n"), double(-0.0)));
        assert!(loose_equals(string("1e3"), double(1000.0)));
        assert!(!loose_equals(string("1px"), int(1)));
        assert!(!loose_equals(string("NaN"), double(NAN)));
        assert!(loose_equals(string("1"), Value::TRUE));
        assert!(loose_equals(Value::FALSE, string("0")));
        assert!(!loose_equals(string("true"), Value::TRUE));
        assert!(!loose_equals(string(""), Value::NULL));
        assert!(!loose_equals(Value::UNDEFINED, string("undefined")));
    }

    #[test]
    fn relational_operators_compare_two_strings_by_code_units() {
        assert!(less_than(string("a"), string("b")));
        assert!(less_than(string("10"), string("9")));
        assert!(less_than(string("Z"), string("a")));
        assert!(less_than(string(""), string("a")));
        assert!(!less_than(string("a"), string("a")));
        assert!(less_equal(string("a"), string("a")));
        assert!(greater_than(string("ab"), string("a")));
        assert!(greater_equal(string("b"), string("a")));
        assert!(greater_than(string("\u{FF61}"), string("\u{1F600}")));
    }

    #[test]
    fn relational_operators_convert_a_string_compared_with_a_number() {
        assert!(!less_than(string("10"), int(9)));
        assert!(greater_than(string("10"), int(9)));
        assert!(less_equal(Value::NULL, string("")));
        assert!(!less_than(string("x"), int(1)));
        assert!(!greater_equal(string("x"), int(1)));
    }

    #[test]
    fn arithmetic_other_than_add_converts_strings_to_numbers() {
        assert_double(sub(string("5"), int(2)), 3.0);
        assert_double(mul(string(" 2 "), string("0x3")), 6.0);
        assert_double(div(string("1"), string("")), INFINITY);
        assert_nan(rem(string("a"), int(2)));
        assert_double(neg(string("7")), -7.0);
        assert_double(neg(string("")), -0.0);
    }

    #[test]
    fn strings_have_a_length_and_code_units_at_indices() {
        let text = string("a\u{1F600}");
        let get = |key: Value| get_property(text, key).unwrap();

        assert_int(get(string("length")), 3);
        assert_string(get(int(0)), "a");
        assert_eq!(
            get(int(1)).as_string().unwrap().units(),
            crate::string::Units::Utf16(&[0xD83D])
        );
        assert_string(get(double(2.0)), "\u{FFFD}");
        assert_string(get(double(-0.0)), "a");
        assert_string(get(string("0")), "a");
        assert_string(get(string("2")), "\u{FFFD}");
        for key in [
            int(3),
            int(-1),
            double(0.5),
            double(NAN),
            double(INFINITY),
            string("00"),
            string("01"),
            string("-0"),
            string("1.0"),
            string(" 1"),
            string(""),
            string("99999999999999999999999"),
            string("charAt"),
            Value::TRUE,
            Value::NULL,
        ] {
            assert_eq!(get(key), Value::UNDEFINED, "{:?}", key.kind());
        }
    }

    #[test]
    fn properties_of_numbers_and_booleans_read_as_undefined() {
        assert_eq!(get_property(int(1), string("length")), Ok(Value::UNDEFINED));
        assert_eq!(get_property(Value::TRUE, int(0)), Ok(Value::UNDEFINED));
    }

    #[test]
    fn reading_a_property_of_undefined_or_null_is_a_type_error() {
        assert_eq!(
            get_property(Value::UNDEFINED, string("length")),
            Err(JsError::TypeError(
                "Cannot read properties of undefined (reading 'length')".to_owned()
            ))
        );
        assert_eq!(
            get_property(Value::NULL, int(0)),
            Err(JsError::TypeError(
                "Cannot read properties of null (reading '0')".to_owned()
            ))
        );
    }

    #[test]
    fn functions_add_as_their_source_text_and_compare_by_identity() {
        let first = function("f", 0, "function f() {}");
        let second = function("f", 0, "function f() {}");

        assert_eq!(
            add(first, int(1)).as_string().unwrap().to_string_lossy(),
            "function f() {}1"
        );
        assert!(strict_equals(first, first));
        assert!(!strict_equals(first, second));
        assert!(!loose_equals(first, second));
    }

    #[test]
    fn a_function_compares_with_a_primitive_as_its_source_text() {
        let value = function("f", 0, "function f() {}");

        assert!(loose_equals(value, string("function f() {}")));
        assert!(loose_equals(string("function f() {}"), value));
        assert!(!loose_equals(value, string("f")));
        assert!(!strict_equals(value, string("function f() {}")));
        assert!(less_than(value, string("z")));
        assert!(!less_than(value, int(1)));
    }

    #[test]
    fn a_function_has_length_and_name_properties() {
        let value = function("add", 2, "function add(a, b) {}");

        assert_eq!(get_property(value, string("length")), Ok(int(2)));
        let name = get_property(value, string("name")).unwrap();
        assert!(name.as_string().unwrap().eq_ascii("add"));
        assert_eq!(get_property(value, string("other")), Ok(Value::UNDEFINED));
        assert_eq!(get_property(value, int(0)), Ok(Value::UNDEFINED));
        assert_eq!(
            get_property(heap_value(), string("length")),
            Ok(Value::UNDEFINED)
        );
    }
}
