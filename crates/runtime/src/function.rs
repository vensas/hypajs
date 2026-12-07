//! Function objects. A function is a heap object that holds the compiled code, its name, its parameter count, its
//! source text and the cells of the variables it captures. Like every object it has a prototype,
//! `Function.prototype`, and properties.
//!
//! A cell is a heap slot that holds the value of one captured variable. The frame that declares the variable and every
//! function object that captures it point to the same cell, so a write through one is seen through all.

use crate::object::{ObjectData, ObjectHeader, ObjectKind, function_prototype};
use crate::string::JsString;
use crate::value::Value;

/// The compiled code of a function. It receives the function object it was called through, the `this` value of the
/// call and the arguments; it reads a parameter beyond `count` as `undefined`. Compiled functions ignore `this` until
/// the compiler supports it; built-in methods such as `push` read it.
pub type Code = unsafe extern "C" fn(
    callee: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
) -> Value;

#[derive(Debug)]
#[repr(C)]
pub struct Function {
    header: ObjectHeader,
    data: ObjectData,
    code: Code,
    name: std::cell::Cell<JsString>,
    source: JsString,
    length: usize,
    captures: &'static [Cell],
}

/// A pointer to the heap slot of a captured variable.
pub type Cell = *mut Value;

/// Allocates a cell holding `value`. It is never freed.
pub fn new_cell(value: Value) -> Cell {
    Box::leak(Box::new(value))
}

impl Function {
    /// Allocates a function object that captures nothing. It is never freed.
    pub fn new(code: Code, name: JsString, length: usize, source: JsString) -> &'static Function {
        Function::closure(code, name, length, source, Vec::new())
    }

    /// Allocates a built-in function, whose source text is `function name() { [native code] }`. It is never freed.
    pub fn native(code: Code, name: &str, length: usize) -> &'static Function {
        let source = JsString::new(&format!("function {name}() {{ [native code] }}"));
        Function::new(code, JsString::new(name), length, source)
    }

    /// Allocates a function object that holds the cells of its captured variables. It is never freed.
    pub fn closure(
        code: Code,
        name: JsString,
        length: usize,
        source: JsString,
        captures: Vec<Cell>,
    ) -> &'static Function {
        Box::leak(Box::new(Function {
            header: ObjectHeader::new(ObjectKind::Function),
            data: ObjectData::new(Some(function_prototype())),
            code,
            name: std::cell::Cell::new(name),
            source,
            length,
            captures: Box::leak(captures.into_boxed_slice()),
        }))
    }

    pub fn as_value(&'static self) -> Value {
        Value::from_object(&self.header)
    }

    pub fn header(&'static self) -> &'static ObjectHeader {
        &self.header
    }

    pub(crate) fn data(&'static self) -> &'static ObjectData {
        &self.data
    }

    /// The read-only `length` and `name` properties.
    pub(crate) fn builtin_property(&self, key: JsString) -> Option<Value> {
        if key.eq_ascii("length") {
            Some(Value::from_i32(
                i32::try_from(self.length).unwrap_or(i32::MAX),
            ))
        } else if key.eq_ascii("name") {
            Some(Value::from_string(self.name.get()))
        } else {
            None
        }
    }

    /// The name `console.log` prints; empty for an anonymous function.
    pub fn name(&self) -> JsString {
        self.name.get()
    }

    /// Names an anonymous function after the computed key it is stored under, as `{ [key]: () => {} }` does.
    pub(crate) fn set_name(&self, name: JsString) {
        self.name.set(name);
    }

    /// The number of declared parameters, the function's `length`.
    pub fn length(&self) -> usize {
        self.length
    }

    /// The source text, which ToString returns.
    pub fn source(&self) -> JsString {
        self.source
    }

    /// The cell of the captured variable at `index`, in the order the compiler listed the captures.
    pub fn capture(&self, index: usize) -> Option<Cell> {
        self.captures.get(index).copied()
    }

    /// Calls the function with `this` undefined, as a plain call `f()` does.
    ///
    /// # Safety
    ///
    /// `arguments` points to `count` initialised values, or `count` is 0.
    pub unsafe fn call(&'static self, arguments: *const Value, count: usize) -> Value {
        unsafe { self.call_with_this(Value::UNDEFINED, arguments, count) }
    }

    /// Calls the function with `this`, as a method call `object.f()` does with the object.
    ///
    /// # Safety
    ///
    /// `arguments` points to `count` initialised values, or `count` is 0.
    pub unsafe fn call_with_this(
        &'static self,
        this: Value,
        arguments: *const Value,
        count: usize,
    ) -> Value {
        unsafe { (self.code)(self.as_value(), this, arguments, count) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn count_arguments(
        callee: Value,
        _: Value,
        _: *const Value,
        count: usize,
    ) -> Value {
        assert!(callee.as_function().is_some());
        Value::from_i32(count as i32)
    }

    unsafe extern "C" fn return_this(_: Value, this: Value, _: *const Value, _: usize) -> Value {
        this
    }

    #[test]
    fn a_plain_call_passes_undefined_as_this_and_a_method_call_its_receiver() {
        let function = Function::native(return_this, "f", 0);

        assert_eq!(
            unsafe { function.call(std::ptr::null(), 0) },
            Value::UNDEFINED
        );
        assert_eq!(
            unsafe { function.call_with_this(Value::TRUE, std::ptr::null(), 0) },
            Value::TRUE
        );
        assert!(function.source().eq_ascii("function f() { [native code] }"));
    }

    #[test]
    fn a_function_value_calls_its_code_with_itself_as_callee() {
        let function = Function::new(count_arguments, JsString::new("f"), 2, JsString::new("src"));
        let value = function.as_value();
        let arguments = [Value::NULL; 3];

        assert!(std::ptr::eq(value.as_function().unwrap(), function));
        assert_eq!(
            unsafe { function.call(arguments.as_ptr(), arguments.len()) },
            Value::from_i32(3)
        );
        assert!(function.name().eq_ascii("f"));
        assert_eq!(function.length(), 2);
        assert!(function.source().eq_ascii("src"));
    }

    #[test]
    fn a_closure_shares_its_cells_with_the_code_that_created_them() {
        let cell = new_cell(Value::from_i32(1));
        let function = Function::closure(
            count_arguments,
            JsString::new(""),
            0,
            JsString::new(""),
            vec![cell],
        );

        let captured = function.capture(0).expect("one capture");
        unsafe { *captured = Value::from_i32(2) };

        assert_eq!(unsafe { *cell }, Value::from_i32(2));
        assert_eq!(function.capture(1), None);
    }

    #[test]
    fn two_functions_are_distinct_values() {
        let first = Function::new(count_arguments, JsString::new(""), 0, JsString::new(""));
        let second = Function::new(count_arguments, JsString::new(""), 0, JsString::new(""));

        assert_ne!(first.as_value(), second.as_value());
    }
}
