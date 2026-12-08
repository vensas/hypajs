use std::cmp::Ordering;

use crate::convert::{to_int32, to_number, to_string, to_uint32};
use crate::error::JsError;
use crate::function::Function;
use crate::object::{PropertyKey, array_index, object_prototype};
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

/// ECMAScript ToPrimitive: a function converts to its source text and any other object to `[object Object]`. An
/// object's own `valueOf` and `toString` are not called yet.
fn to_primitive(value: Value) -> Value {
    match value.kind() {
        Kind::HeapPointer(_) => Value::from_string(to_string(value)),
        _ => value,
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

/// ECMAScript Number::exponentiate. It differs from IEEE `pow` where the result is NaN: a NaN exponent and a base
/// of ±1 with an infinite exponent.
pub fn exponentiate(base: Value, exponent: Value) -> Value {
    let (base, exponent) = (to_number(base), to_number(exponent));
    if exponent.is_nan() || (base.abs() == 1.0 && exponent.is_infinite()) {
        return Value::from_f64(f64::NAN);
    }
    Value::from_f64(base.powf(exponent))
}

pub fn bit_and(left: Value, right: Value) -> Value {
    Value::from_i32(to_int32(left) & to_int32(right))
}

pub fn bit_or(left: Value, right: Value) -> Value {
    Value::from_i32(to_int32(left) | to_int32(right))
}

pub fn bit_xor(left: Value, right: Value) -> Value {
    Value::from_i32(to_int32(left) ^ to_int32(right))
}

pub fn bit_not(value: Value) -> Value {
    Value::from_i32(!to_int32(value))
}

/// The shifts use only the low five bits of the count.
pub fn shift_left(left: Value, right: Value) -> Value {
    Value::from_i32(to_int32(left).wrapping_shl(to_uint32(right)))
}

pub fn shift_right(left: Value, right: Value) -> Value {
    Value::from_i32(to_int32(left).wrapping_shr(to_uint32(right)))
}

/// The result is unsigned, so it is a double when it does not fit an int32.
pub fn shift_right_unsigned(left: Value, right: Value) -> Value {
    let result = to_uint32(left).wrapping_shr(to_uint32(right));
    i32::try_from(result).map_or_else(|_| Value::from_f64(f64::from(result)), Value::from_i32)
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

/// Two heap pointers are equal when they are the same pointer. An object compared with a string, number or boolean
/// compares as its primitive value. Two strings compare their text; any other mix of strings, numbers and booleans
/// compares the operands' ToNumber.
pub fn loose_equals(left: Value, right: Value) -> bool {
    match (left.kind(), right.kind()) {
        (Kind::Undefined | Kind::Null, Kind::Undefined | Kind::Null) => true,
        (Kind::Undefined | Kind::Null, _) | (_, Kind::Undefined | Kind::Null) => false,
        (Kind::HeapPointer(left), Kind::HeapPointer(right)) => left == right,
        (Kind::HeapPointer(_), _) => loose_equals(to_primitive(left), right),
        (_, Kind::HeapPointer(_)) => loose_equals(left, to_primitive(right)),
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

/// Reads `object[key]` along the prototype chain. A string has `length` and its code units at integer indices; any
/// other property of a primitive comes from `Object.prototype`, because the prototypes of primitives have no
/// properties yet.
pub fn get_property(object: Value, key: Value) -> Result<Value, JsError> {
    match object.kind() {
        Kind::Undefined | Kind::Null => Err(JsError::TypeError(format!(
            "Cannot read properties of {} (reading '{}')",
            to_string(object).to_string_lossy(),
            to_string(key).to_string_lossy()
        ))),
        Kind::String(string) => Ok(string_property(string, key)
            .unwrap_or_else(|| inherited_property(PropertyKey::from_value(key)))),
        Kind::HeapPointer(_) => Ok(object.as_object().map_or(Value::UNDEFINED, |header| {
            if let Some(array) = header.as_array()
                && let Some(element) = index_of(key).and_then(|index| array.element(index))
            {
                return element;
            }
            header.get(PropertyKey::from_value(key), object)
        })),
        _ => Ok(inherited_property(PropertyKey::from_value(key))),
    }
}

/// The array index a key names, found without converting a number key to a string.
fn index_of(key: Value) -> Option<u32> {
    match key.kind() {
        Kind::Int32(index) => u32::try_from(index).ok(),
        Kind::Double(number)
            if number.fract() == 0.0 && (0.0..4_294_967_295.0).contains(&number) =>
        {
            Some(number as u32)
        }
        Kind::String(key) => array_index(key),
        _ => None,
    }
}

/// A property of a number or boolean, or one a string does not have itself, from the properties `Object.prototype`
/// holds. There are no `Number.prototype`, `String.prototype` or `Boolean.prototype` yet, so `__proto__` is
/// `Object.prototype`.
fn inherited_property(key: PropertyKey) -> Value {
    let prototype = object_prototype();
    if key.string().eq_ascii("__proto__") {
        return prototype.as_value();
    }
    prototype.get(key, prototype.as_value())
}

/// `object[key] = value`. Writing a property of `undefined` or `null` throws a TypeError; writing one of a string,
/// number or boolean has no effect, as in sloppy mode.
pub fn set_property(object: Value, key: Value, value: Value) -> Result<(), JsError> {
    match object.kind() {
        Kind::Undefined | Kind::Null => Err(JsError::TypeError(format!(
            "Cannot set properties of {} (setting '{}')",
            to_string(object).to_string_lossy(),
            to_string(key).to_string_lossy()
        ))),
        Kind::HeapPointer(_) => match object.as_object() {
            Some(header) => match (header.as_array(), index_of(key)) {
                (Some(array), Some(index)) => {
                    array.set_element(index, value);
                    Ok(())
                }
                _ => header.set(PropertyKey::from_value(key), value),
            },
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// `delete object[key]`: whether the property is gone. A string's `length` and indices cannot be deleted.
pub fn delete_property(object: Value, key: Value) -> Result<bool, JsError> {
    match object.kind() {
        Kind::Undefined | Kind::Null => Err(JsError::TypeError(
            "Cannot convert undefined or null to object".to_owned(),
        )),
        Kind::String(string) => Ok(string_property(string, key).is_none()),
        Kind::HeapPointer(_) => Ok(object
            .as_object()
            .is_none_or(|header| header.delete(PropertyKey::from_value(key)))),
        _ => Ok(true),
    }
}

/// `key in object`. Only an object has properties to search; any other right operand throws a TypeError.
pub fn has_property(key: Value, object: Value) -> Result<bool, JsError> {
    match object.as_object() {
        Some(header) => Ok(header.has(PropertyKey::from_value(key))),
        None => Err(JsError::TypeError(format!(
            "Cannot use 'in' operator to search for '{}' in {}",
            to_string(key).to_string_lossy(),
            to_string(object).to_string_lossy()
        ))),
    }
}

/// `value instanceof target`. A right operand that is no object or not callable throws a TypeError.
pub fn instance_of(value: Value, target: Value) -> Result<bool, JsError> {
    let Some(object) = target.as_object() else {
        return Err(JsError::TypeError(
            "Right-hand side of 'instanceof' is not an object".to_owned(),
        ));
    };
    let Some(function) = object.as_function() else {
        return Err(JsError::TypeError(
            "Right-hand side of 'instanceof' is not callable".to_owned(),
        ));
    };
    ordinary_has_instance(value, function)
}

/// ECMAScript OrdinaryHasInstance: whether the `prototype` of the function, or of the target of a bound function, is
/// on the prototype chain of `value`. A primitive is no instance; a `prototype` that is no object throws a TypeError.
pub(crate) fn ordinary_has_instance(
    value: Value,
    function: &'static Function,
) -> Result<bool, JsError> {
    let function = function.bound_target();
    let Some(object) = value.as_object() else {
        return Ok(false);
    };
    let prototype = function.header().get(
        PropertyKey::new(JsString::new("prototype")),
        function.as_value(),
    );
    let Some(prototype) = prototype.as_object() else {
        return Err(JsError::TypeError(format!(
            "Function has non-object prototype '{}' in instanceof check",
            to_string(prototype).to_string_lossy()
        )));
    };
    let mut current = object.prototype();
    while let Some(link) = current {
        if std::ptr::eq(link, prototype) {
            return Ok(true);
        }
        current = link.prototype();
    }
    Ok(false)
}

/// `new callee(...arguments)`. A callee that is no constructor throws a TypeError that names it with `text`.
pub fn construct(callee: Value, arguments: &[Value], text: &str) -> Result<Value, JsError> {
    match callee.as_function() {
        Some(function) if function.is_constructor() => Ok(function.construct(arguments)),
        _ => Err(JsError::TypeError(format!("{text} is not a constructor"))),
    }
}

/// The `length` or the code unit at an index of a string; `None` for any other key.
fn string_property(string: JsString, key: Value) -> Option<Value> {
    let index = match key.kind() {
        Kind::Int32(index) => usize::try_from(index).ok(),
        Kind::Double(number) if number.fract() == 0.0 && number >= 0.0 => {
            Some(number as usize).filter(|&index| (index as f64) == number)
        }
        Kind::String(key) if key.eq_ascii("length") => {
            let length = i32::try_from(string.len()).expect("string lengths fit i32");
            return Some(Value::from_i32(length));
        }
        Kind::String(key) => array_index(key).map(|index| index as usize),
        _ => None,
    };
    index
        .and_then(|index| string.code_unit(index))
        .map(|unit| Value::from_string(JsString::from_utf16(&[unit])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::Function;
    use crate::object::{Object, object_prototype};

    const NAN: f64 = f64::NAN;
    const INFINITY: f64 = f64::INFINITY;

    fn int(value: i32) -> Value {
        Value::from_i32(value)
    }

    fn double(value: f64) -> Value {
        Value::from_f64(value)
    }

    fn heap_value() -> Value {
        Object::new().as_value()
    }

    unsafe extern "C" fn no_code(_: Value, _: Value, _: *const Value, _: usize) -> Value {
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
    }

    #[test]
    fn an_object_converts_to_object_object_as_an_operand() {
        let (first, second) = (heap_value(), heap_value());

        assert_string(add(first, int(1)), "[object Object]1");
        assert!(less_equal(first, second));
        assert!(!less_than(first, second));
        assert!(loose_equals(first, string("[object Object]")));
        assert!(loose_equals(string("[object Object]"), first));
        assert!(!strict_equals(first, string("[object Object]")));
        assert_nan(sub(first, int(1)));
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

    #[test]
    fn properties_are_read_written_and_deleted_by_name_and_by_computed_key() {
        let object = heap_value();

        set_property(object, string("a"), int(1)).unwrap();
        set_property(object, int(2), int(3)).unwrap();
        set_property(object, double(1.5), int(4)).unwrap();
        assert_eq!(get_property(object, string("a")), Ok(int(1)));
        assert_eq!(get_property(object, string("2")), Ok(int(3)));
        assert_eq!(get_property(object, double(2.0)), Ok(int(3)));
        assert_eq!(get_property(object, string("1.5")), Ok(int(4)));
        assert_eq!(get_property(object, string("b")), Ok(Value::UNDEFINED));
        assert_eq!(delete_property(object, string("a")), Ok(true));
        assert_eq!(get_property(object, string("a")), Ok(Value::UNDEFINED));
        assert_eq!(has_property(int(2), object), Ok(true));
        assert_eq!(has_property(string("a"), object), Ok(false));
    }

    #[test]
    fn writing_or_deleting_a_property_of_undefined_or_null_is_a_type_error() {
        assert_eq!(
            set_property(Value::NULL, string("x"), int(1)),
            Err(JsError::TypeError(
                "Cannot set properties of null (setting 'x')".to_owned()
            ))
        );
        assert_eq!(
            set_property(Value::UNDEFINED, int(1), int(1)),
            Err(JsError::TypeError(
                "Cannot set properties of undefined (setting '1')".to_owned()
            ))
        );
        assert_eq!(
            delete_property(Value::NULL, string("x")),
            Err(JsError::TypeError(
                "Cannot convert undefined or null to object".to_owned()
            ))
        );
    }

    #[test]
    fn in_needs_an_object_on_the_right() {
        assert_eq!(
            has_property(string("x"), int(1)),
            Err(JsError::TypeError(
                "Cannot use 'in' operator to search for 'x' in 1".to_owned()
            ))
        );
        assert_eq!(
            has_property(string("x"), string("abc")),
            Err(JsError::TypeError(
                "Cannot use 'in' operator to search for 'x' in abc".to_owned()
            ))
        );
        assert_eq!(
            has_property(string("length"), function("f", 0, "")),
            Ok(true)
        );
    }

    #[test]
    fn primitives_ignore_writes_and_keep_their_own_properties() {
        let text = string("abc");

        assert_eq!(set_property(text, string("x"), int(1)), Ok(()));
        assert_eq!(get_property(text, string("x")), Ok(Value::UNDEFINED));
        assert_eq!(set_property(int(1), string("x"), int(1)), Ok(()));
        assert_eq!(delete_property(text, string("length")), Ok(false));
        assert_eq!(delete_property(text, int(0)), Ok(false));
        assert_eq!(delete_property(text, int(5)), Ok(true));
        assert_eq!(delete_property(int(1), string("x")), Ok(true));
    }

    #[test]
    fn primitives_inherit_the_properties_of_object_prototype() {
        let key = string("inheritedByPrimitives");
        object_prototype()
            .set(PropertyKey::from_value(key), int(7))
            .unwrap();

        assert_eq!(get_property(string("abc"), key), Ok(int(7)));
        assert_eq!(get_property(int(1), key), Ok(int(7)));
        assert_eq!(get_property(heap_value(), key), Ok(int(7)));
        assert_eq!(
            get_property(int(1), string("__proto__")),
            Ok(object_prototype().as_value())
        );
        object_prototype().delete(PropertyKey::from_value(key));
    }

    #[test]
    fn a_function_keeps_its_length_and_name_and_takes_other_properties() {
        let value = function("f", 1, "function f(a) {}");

        set_property(value, string("length"), int(5)).unwrap();
        set_property(value, string("x"), int(2)).unwrap();
        assert_eq!(get_property(value, string("length")), Ok(int(1)));
        assert_eq!(get_property(value, string("x")), Ok(int(2)));
        assert_eq!(delete_property(value, string("name")), Ok(false));
        assert_eq!(delete_property(value, string("x")), Ok(true));
    }

    #[test]
    fn exponentiate_follows_number_exponentiate() {
        assert_double(exponentiate(int(2), int(10)), 1024.0);
        assert_double(exponentiate(int(-2), int(2)), 4.0);
        assert_double(exponentiate(int(2), int(-1)), 0.5);
        assert_double(exponentiate(double(NAN), int(0)), 1.0);
        assert_nan(exponentiate(int(1), double(NAN)));
        assert_nan(exponentiate(int(1), double(INFINITY)));
        assert_nan(exponentiate(int(-1), double(-INFINITY)));
        assert_double(exponentiate(double(-0.0), int(-1)), -INFINITY);
        assert_double(exponentiate(string("3"), Value::TRUE), 3.0);
        assert_nan(exponentiate(Value::UNDEFINED, int(1)));
    }

    #[test]
    fn bitwise_operators_convert_with_to_int32() {
        assert_int(bit_and(int(5), int(3)), 1);
        assert_int(bit_or(int(5), int(3)), 7);
        assert_int(bit_xor(int(5), int(3)), 6);
        assert_int(bit_not(int(5)), -6);
        assert_int(bit_or(double(4_294_967_297.5), int(0)), 1);
        assert_int(bit_or(double(2_147_483_648.0), int(0)), i32::MIN);
        assert_int(bit_or(double(-1.9), int(0)), -1);
        assert_int(bit_or(double(NAN), int(0)), 0);
        assert_int(bit_or(double(INFINITY), int(0)), 0);
        assert_int(bit_or(double(1e21), int(0)), -559_939_584);
        assert_int(bit_or(string("12"), Value::TRUE), 13);
        assert_int(bit_not(Value::UNDEFINED), -1);
        assert_int(bit_and(Value::NULL, int(-1)), 0);
        assert_int(bit_or(heap_value(), int(0)), 0);
    }

    #[test]
    fn shifts_use_the_low_five_bits_of_the_count() {
        assert_int(shift_left(int(1), int(4)), 16);
        assert_int(shift_left(int(1), int(31)), i32::MIN);
        assert_int(shift_left(int(1), int(32)), 1);
        assert_int(shift_left(int(1), int(-1)), i32::MIN);
        assert_int(shift_right(int(-16), int(2)), -4);
        assert_int(shift_right(int(-16), int(33)), -8);
        assert_int(shift_right_unsigned(int(16), int(2)), 4);
        assert_double(shift_right_unsigned(int(-1), int(0)), 4_294_967_295.0);
        assert_int(shift_right_unsigned(int(-16), int(28)), 15);
    }
}
