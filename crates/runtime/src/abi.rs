//! The functions compiled code calls. Each forwards to the Rust function of the same name.

use crate::convert::{self, TypeOf};
use crate::ops;
use crate::value::Value;

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_to_number(value: Value) -> f64 {
    convert::to_number(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_to_boolean(value: Value) -> bool {
    convert::to_boolean(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_typeof(value: Value) -> TypeOf {
    convert::type_of(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_add(left: Value, right: Value) -> Value {
    ops::add(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_sub(left: Value, right: Value) -> Value {
    ops::sub(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_mul(left: Value, right: Value) -> Value {
    ops::mul(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_div(left: Value, right: Value) -> Value {
    ops::div(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_rem(left: Value, right: Value) -> Value {
    ops::rem(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_neg(value: Value) -> Value {
    ops::neg(value)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_loose_equals(left: Value, right: Value) -> bool {
    ops::loose_equals(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_strict_equals(left: Value, right: Value) -> bool {
    ops::strict_equals(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_less_than(left: Value, right: Value) -> bool {
    ops::less_than(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_less_equal(left: Value, right: Value) -> bool {
    ops::less_equal(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_greater_than(left: Value, right: Value) -> bool {
    ops::greater_than(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_greater_equal(left: Value, right: Value) -> bool {
    ops::greater_equal(left, right)
}
