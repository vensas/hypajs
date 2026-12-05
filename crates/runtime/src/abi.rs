//! The functions compiled code calls. Each forwards to the Rust function of the same name.

use std::io::{self, Write};

use crate::convert::{self, TypeOf};
use crate::value::{Kind, Value};
use crate::{ops, print};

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

/// Unary `+`: ToNumber, boxed. An int32 stays an int32.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_to_number_value(value: Value) -> Value {
    match value.kind() {
        Kind::Int32(_) => value,
        _ => Value::from_f64(convert::to_number(value)),
    }
}

/// Prints the values as `console.log` does, followed by a line break.
///
/// # Safety
///
/// `values` points to `count` initialised values, or `count` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_console_log(values: *const Value, count: usize) {
    let values = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(values, count) }
    };
    // Exceptions do not exist yet, so a failed write cannot be thrown; the program keeps running.
    let _ = io::stdout()
        .lock()
        .write_all(print::console_log_line(values).as_bytes());
}

/// Throws the ReferenceError of an access to a `let` or `const` before its declaration ran. Exceptions do not
/// exist yet, so the error is always uncaught: it is printed and the process exits with status 1, as in Node.
///
/// # Safety
///
/// `name` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_throw_tdz(name: *const u8, length: usize) -> ! {
    let name = unsafe { std::slice::from_raw_parts(name, length) };
    let name = String::from_utf8_lossy(name);
    let _ = io::stdout().flush();
    let _ = writeln!(
        io::stderr(),
        "Uncaught ReferenceError: Cannot access '{name}' before initialization"
    );
    std::process::exit(1)
}
