use crate::convert::to_number;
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

pub fn add(left: Value, right: Value) -> Value {
    int32_operands(left, right)
        .and_then(|(left, right)| left.checked_add(right))
        .map_or_else(
            || double_result(left, right, |left, right| left + right),
            Value::from_i32,
        )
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
        (Kind::Int32(_) | Kind::Double(_), Kind::Int32(_) | Kind::Double(_)) => {
            to_number(left) == to_number(right)
        }
        _ => false,
    }
}

/// Heap kinds do not exist yet: two heap pointers are equal when they are the same pointer, and a heap pointer
/// never equals a value of another kind.
pub fn loose_equals(left: Value, right: Value) -> bool {
    match (left.kind(), right.kind()) {
        (Kind::Undefined | Kind::Null, Kind::Undefined | Kind::Null) => true,
        (Kind::Undefined | Kind::Null, _) | (_, Kind::Undefined | Kind::Null) => false,
        (Kind::HeapPointer(left), Kind::HeapPointer(right)) => left == right,
        (Kind::HeapPointer(_), _) | (_, Kind::HeapPointer(_)) => false,
        _ => to_number(left) == to_number(right),
    }
}

pub fn less_than(left: Value, right: Value) -> bool {
    to_number(left) < to_number(right)
}

pub fn less_equal(left: Value, right: Value) -> bool {
    to_number(left) <= to_number(right)
}

pub fn greater_than(left: Value, right: Value) -> bool {
    to_number(left) > to_number(right)
}

pub fn greater_equal(left: Value, right: Value) -> bool {
    to_number(left) >= to_number(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::NonNull;

    const NAN: f64 = f64::NAN;
    const INFINITY: f64 = f64::INFINITY;

    fn int(value: i32) -> Value {
        Value::from_i32(value)
    }

    fn double(value: f64) -> Value {
        Value::from_f64(value)
    }

    fn heap_value(target: &mut u8) -> Value {
        Value::from_heap_ptr(NonNull::from(target)).unwrap()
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
        let (mut first, mut second) = (0_u8, 0_u8);
        let (first, second) = (heap_value(&mut first), heap_value(&mut second));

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
}
