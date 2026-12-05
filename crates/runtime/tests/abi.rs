use hypajs_runtime::{
    TypeOf, Value, hypajs_add, hypajs_div, hypajs_greater_equal, hypajs_greater_than,
    hypajs_less_equal, hypajs_less_than, hypajs_loose_equals, hypajs_mul, hypajs_neg, hypajs_rem,
    hypajs_strict_equals, hypajs_sub, hypajs_to_boolean, hypajs_to_number, hypajs_typeof,
};

type Unary<Output> = extern "C" fn(Value) -> Output;
type Binary<Output> = extern "C" fn(Value, Value) -> Output;

fn int(value: i32) -> Value {
    Value::from_i32(value)
}

#[test]
fn exported_conversions_use_the_c_abi() {
    let to_number: Unary<f64> = hypajs_to_number;
    let to_boolean: Unary<bool> = hypajs_to_boolean;
    let type_of: Unary<TypeOf> = hypajs_typeof;

    assert_eq!(to_number(Value::TRUE), 1.0);
    assert!(to_number(Value::UNDEFINED).is_nan());
    assert!(to_boolean(int(7)));
    assert!(!to_boolean(Value::NULL));
    assert_eq!(type_of(Value::NULL), TypeOf::Object);
    assert_eq!(type_of(int(7)) as u8, 3);
}

#[test]
fn exported_arithmetic_uses_the_c_abi() {
    let binary: [(Binary<Value>, Value); 5] = [
        (hypajs_add, int(9)),
        (hypajs_sub, int(5)),
        (hypajs_mul, int(14)),
        (hypajs_div, Value::from_f64(3.5)),
        (hypajs_rem, int(1)),
    ];
    for (operation, expected) in binary {
        assert_eq!(operation(int(7), int(2)), expected);
    }

    let neg: Unary<Value> = hypajs_neg;
    assert_eq!(neg(int(7)), int(-7));
    assert_eq!(
        hypajs_add(int(i32::MAX), int(1)),
        Value::from_f64(2_147_483_648.0)
    );
}

#[test]
fn exported_comparisons_use_the_c_abi() {
    let comparisons: [(Binary<bool>, bool, bool); 6] = [
        (hypajs_loose_equals, false, true),
        (hypajs_strict_equals, false, true),
        (hypajs_less_than, true, false),
        (hypajs_less_equal, true, true),
        (hypajs_greater_than, false, false),
        (hypajs_greater_equal, false, true),
    ];
    for (operation, one_to_two, two_to_two) in comparisons {
        assert_eq!(operation(int(1), int(2)), one_to_two);
        assert_eq!(operation(int(2), Value::from_f64(2.0)), two_to_two);
        assert!(!operation(
            Value::from_f64(f64::NAN),
            Value::from_f64(f64::NAN)
        ));
    }
    assert!(hypajs_loose_equals(Value::NULL, Value::UNDEFINED));
    assert!(!hypajs_strict_equals(Value::NULL, Value::UNDEFINED));
}

#[test]
fn exported_symbols_are_not_mangled() {
    unsafe extern "C" {
        #[link_name = "hypajs_add"]
        safe fn linked_add(left: u64, right: u64) -> u64;
        #[link_name = "hypajs_less_than"]
        safe fn linked_less_than(left: u64, right: u64) -> bool;
        #[link_name = "hypajs_to_number"]
        safe fn linked_to_number(value: u64) -> f64;
    }

    let (two, three) = (int(2).to_bits(), int(3).to_bits());
    assert_eq!(linked_add(two, three), int(5).to_bits());
    assert!(linked_less_than(two, three));
    assert_eq!(linked_to_number(three), 3.0);
}
