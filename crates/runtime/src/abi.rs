//! The functions compiled code calls. Each forwards to the Rust function of the same name.
//!
//! A function that can throw returns a value; when it throws, that value is [`Value::EXCEPTION`] and the thrown
//! value is pending until `hypajs_catch` takes it.

use std::io::{self, Write};

use crate::array::{Array, ArrayIterator};
use crate::convert::{self, TypeOf};
use crate::error::{self, ErrorKind, JsError};
use crate::exception::{self, raise, raise_error};
use crate::function::{self, Cell, Code, Function};
use crate::object::{self, Object, PropertyKey};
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

/// `typeof` as a string value.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_typeof_value(value: Value) -> Value {
    Value::from_string(convert::type_of(value).as_js_string())
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_to_string(value: Value) -> Value {
    Value::from_string(convert::to_string(value))
}

/// Throws a RangeError when a concatenation exceeds the maximum string length.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_add(left: Value, right: Value) -> Value {
    ops::add(left, right).unwrap_or_else(raise_error)
}

/// Throws a TypeError when `object` is undefined or null.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_get_property(object: Value, key: Value) -> Value {
    ops::get_property(object, key).unwrap_or_else(raise_error)
}

/// `object[key] = value`; returns `value`. Throws a TypeError when `object` is undefined or null, or when the write
/// would make a prototype chain cyclic.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_set_property(object: Value, key: Value, value: Value) -> Value {
    match ops::set_property(object, key, value) {
        Ok(()) => value,
        Err(error) => raise_error(error),
    }
}

/// `delete object[key]` as a boolean value. Throws a TypeError when `object` is undefined or null.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_delete_property(object: Value, key: Value) -> Value {
    ops::delete_property(object, key).map_or_else(raise_error, Value::from_bool)
}

/// `key in object` as a boolean value. Throws a TypeError when `object` is no object.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_has_property(key: Value, object: Value) -> Value {
    ops::has_property(key, object).map_or_else(raise_error, Value::from_bool)
}

/// Allocates an empty object whose prototype is `Object.prototype`.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_new_object() -> Value {
    Object::new().as_value()
}

/// Gives the object made by an object literal the own property `key`, as `key: value` does.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_define_property(object: Value, key: Value, value: Value) {
    object
        .as_object()
        .expect("compiled code defines properties only on the object of a literal")
        .define(PropertyKey::from_value(key), value);
}

/// `[key]: function` in an object literal, where the value is an anonymous function or arrow: the function takes the
/// key as its name before it becomes the own property.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_define_named_property(object: Value, key: Value, value: Value) {
    let key = PropertyKey::from_value(key);
    if let Some(function) = value.as_function() {
        function.set_name(key.string());
    }
    object
        .as_object()
        .expect("compiled code defines properties only on the object of a literal")
        .define(key, value);
}

/// `__proto__: prototype` in an object literal: an object or `null` becomes the prototype of `object`, which the
/// literal has just made; any other value is ignored.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_init_prototype(object: Value, prototype: Value) {
    let object = object
        .as_object()
        .expect("compiled code sets the prototype only of the object of a literal");
    let prototype = match prototype.kind() {
        Kind::Null => None,
        Kind::HeapPointer(_) => prototype.as_object(),
        _ => return,
    };
    object
        .set_prototype(prototype)
        .expect("the new object is in no prototype chain yet");
}

/// `Object.prototype`.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_object_prototype() -> Value {
    object::object_prototype().as_value()
}

/// Allocates the array of an array literal with the `count` values as its elements; [`Value::HOLE`] leaves a hole.
///
/// # Safety
///
/// `values` points to `count` initialised values, or `count` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_new_array(values: *const Value, count: usize) -> Value {
    let values = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(values, count) }
    };
    Array::from_values(values).as_value()
}

/// The iterator of a `for`-`of` loop over `value`. Throws a TypeError when `value` is not iterable; `text` names it
/// in the message.
///
/// # Safety
///
/// `text` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_iterate(value: Value, text: *const u8, length: usize) -> Value {
    match ArrayIterator::new(value) {
        Some(iterator) => iterator.as_value(),
        None => {
            let text = unsafe { std::slice::from_raw_parts(text, length) };
            raise_error(JsError::TypeError(format!(
                "{} is not iterable",
                String::from_utf8_lossy(text)
            )))
        }
    }
}

/// The iterator of a `for`-`in` loop over the keys of `value`.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_enumerate_keys(value: Value) -> Value {
    ArrayIterator::for_in(value).as_value()
}

/// Moves the iterator that `hypajs_iterate` or `hypajs_enumerate_keys` made to its next element; returns whether
/// there is one.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_iterator_step(iterator: Value) -> bool {
    iterator_of(iterator).step()
}

/// The element the iterator moved to last.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_iterator_value(iterator: Value) -> Value {
    iterator_of(iterator).value()
}

fn iterator_of(value: Value) -> &'static ArrayIterator {
    value
        .as_object()
        .and_then(|object| object.as_iterator())
        .expect("compiled code steps only the iterators it made")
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
pub extern "C" fn hypajs_exponentiate(left: Value, right: Value) -> Value {
    ops::exponentiate(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_bit_and(left: Value, right: Value) -> Value {
    ops::bit_and(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_bit_or(left: Value, right: Value) -> Value {
    ops::bit_or(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_bit_xor(left: Value, right: Value) -> Value {
    ops::bit_xor(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_shift_left(left: Value, right: Value) -> Value {
    ops::shift_left(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_shift_right(left: Value, right: Value) -> Value {
    ops::shift_right(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_shift_right_unsigned(left: Value, right: Value) -> Value {
    ops::shift_right_unsigned(left, right)
}

#[unsafe(no_mangle)]
pub extern "C" fn hypajs_bit_not(value: Value) -> Value {
    ops::bit_not(value)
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
    // A failed write is not thrown; the program keeps running.
    let _ = io::stdout()
        .lock()
        .write_all(print::console_log_line(values).as_bytes());
}

/// Throws the ReferenceError of an access to a `let` or `const` before its declaration ran.
///
/// # Safety
///
/// `name` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_throw_tdz(name: *const u8, length: usize) {
    let name = unsafe { std::slice::from_raw_parts(name, length) };
    let name = String::from_utf8_lossy(name);
    raise_error(JsError::ReferenceError(format!(
        "Cannot access '{name}' before initialization"
    )));
}

/// Throws the ReferenceError of reading a variable that no scope declares.
///
/// # Safety
///
/// `name` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_throw_not_defined(name: *const u8, length: usize) {
    let name = unsafe { std::slice::from_raw_parts(name, length) };
    let name = String::from_utf8_lossy(name);
    raise_error(JsError::ReferenceError(format!("{name} is not defined")));
}

/// `throw value`: makes `value` the pending exception.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_throw(value: Value) {
    raise(value);
}

/// Takes the pending exception, which a `catch` or `finally` block receives.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_catch() -> Value {
    exception::take_exception().expect("compiled code catches only after a throw")
}

/// Prints the pending exception as uncaught on stderr and exits with status 1.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_report_uncaught() -> ! {
    exception::report_uncaught(hypajs_catch())
}

/// The error constructor numbered `kind` in [`ErrorKind`].
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_error_constructor(kind: u64) -> Value {
    error::error_constructor(
        ErrorKind::from_index(kind).expect("compiled code names a known error kind"),
    )
}

/// Allocates a function object. `name` and `source` are strings; the name is empty for an anonymous function. The
/// function object keeps the `count` cells of its captured variables. A `constructor` can be called with `new`.
///
/// # Safety
///
/// `cells` points to `count` cells, or `count` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_new_function(
    code: Code,
    name: Value,
    length: usize,
    source: Value,
    cells: *const Cell,
    count: usize,
    constructor: bool,
) -> Value {
    let name = name.as_string().expect("a function name is a string");
    let source = source.as_string().expect("a function source is a string");
    let captures = if count == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(cells, count) }.to_vec()
    };
    Function::closure(code, name, length, source, captures, constructor).as_value()
}

/// `new callee(...arguments)` with `count` arguments. Throws a TypeError when `callee` is no constructor; `text`
/// names the callee in its message.
///
/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0. `text` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_construct(
    callee: Value,
    arguments: *const Value,
    count: usize,
    text: *const u8,
    length: usize,
) -> Value {
    let arguments = if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(arguments, count) }
    };
    let text = unsafe { std::slice::from_raw_parts(text, length) };
    ops::construct(callee, arguments, &String::from_utf8_lossy(text)).unwrap_or_else(raise_error)
}

/// `value instanceof target` as a boolean value. Throws a TypeError when `target` is not callable or its `prototype`
/// is no object.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_instance_of(value: Value, target: Value) -> Value {
    ops::instance_of(value, target).map_or_else(raise_error, Value::from_bool)
}

/// The `this` of the program's top level.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_module_this() -> Value {
    object::module_this().as_value()
}

/// The `this` of a sloppy function: `undefined` and `null` become the stand-in for the global object, and any other
/// value stays as it is, also a primitive, because there are no wrapper objects yet.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_sloppy_this(this: Value) -> Value {
    match this.kind() {
        Kind::Undefined | Kind::Null => object::global_this().as_value(),
        _ => this,
    }
}

/// Allocates the cell of a captured variable, holding `value`.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_new_cell(value: Value) -> Cell {
    function::new_cell(value)
}

/// The cell of the captured variable at `index` of the function object `callee`.
#[unsafe(no_mangle)]
pub extern "C" fn hypajs_capture(callee: Value, index: usize) -> Cell {
    callee
        .as_function()
        .and_then(|function| function.capture(index))
        .expect("compiled code reads only the captures of its own function")
}

/// The argument at `index`, or `undefined` beyond the `count` arguments of the call.
///
/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_argument(
    arguments: *const Value,
    count: usize,
    index: usize,
) -> Value {
    if index < count {
        unsafe { *arguments.add(index) }
    } else {
        Value::UNDEFINED
    }
}

/// Calls `callee` with `count` arguments. Throws a TypeError when `callee` is not a function; `text` names the callee
/// in its message.
///
/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0. `text` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_call(
    callee: Value,
    arguments: *const Value,
    count: usize,
    text: *const u8,
    length: usize,
) -> Value {
    unsafe { hypajs_call_method(callee, Value::UNDEFINED, arguments, count, text, length) }
}

/// Calls `callee` with `this` and `count` arguments, as `this.key(...)` does with the value of `this.key`. Throws a
/// TypeError when `callee` is not a function; `text` names the callee in its message.
///
/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0. `text` points to `length` bytes of UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hypajs_call_method(
    callee: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
    text: *const u8,
    length: usize,
) -> Value {
    match callee.as_function() {
        Some(function) => unsafe { function.call_with_this(this, arguments, count) },
        None => {
            let text = unsafe { std::slice::from_raw_parts(text, length) };
            raise_error(JsError::TypeError(format!(
                "{} is not a function",
                String::from_utf8_lossy(text)
            )))
        }
    }
}
