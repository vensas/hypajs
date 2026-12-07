//! Function objects. A function is a heap object that holds the compiled code, its name, its parameter count and its
//! source text.

use crate::object::{ObjectHeader, ObjectKind};
use crate::string::JsString;
use crate::value::Value;

/// The compiled code of a function. It receives the function object it was called through and the arguments; it
/// reads a parameter beyond `count` as `undefined`.
pub type Code = unsafe extern "C" fn(callee: Value, arguments: *const Value, count: usize) -> Value;

#[derive(Debug)]
#[repr(C)]
pub struct Function {
    header: ObjectHeader,
    code: Code,
    name: JsString,
    source: JsString,
    length: usize,
}

impl Function {
    /// Allocates a function object. It is never freed.
    pub fn new(code: Code, name: JsString, length: usize, source: JsString) -> &'static Function {
        Box::leak(Box::new(Function {
            header: ObjectHeader::new(ObjectKind::Function),
            code,
            name,
            source,
            length,
        }))
    }

    pub fn as_value(&'static self) -> Value {
        Value::from_object(&self.header)
    }

    /// The name `console.log` prints; empty for an anonymous function.
    pub fn name(&self) -> JsString {
        self.name
    }

    /// The number of declared parameters, the function's `length`.
    pub fn length(&self) -> usize {
        self.length
    }

    /// The source text, which ToString returns.
    pub fn source(&self) -> JsString {
        self.source
    }

    /// # Safety
    ///
    /// `arguments` points to `count` initialised values, or `count` is 0.
    pub unsafe fn call(&'static self, arguments: *const Value, count: usize) -> Value {
        unsafe { (self.code)(self.as_value(), arguments, count) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn count_arguments(callee: Value, _: *const Value, count: usize) -> Value {
        assert!(callee.as_function().is_some());
        Value::from_i32(count as i32)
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
    fn two_functions_are_distinct_values() {
        let first = Function::new(count_arguments, JsString::new(""), 0, JsString::new(""));
        let second = Function::new(count_arguments, JsString::new(""), 0, JsString::new(""));

        assert_ne!(first.as_value(), second.as_value());
    }
}
