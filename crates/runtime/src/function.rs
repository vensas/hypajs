//! Function objects. A function is a heap object that holds the compiled code, its name, its parameter count, its
//! source text and the cells of the variables it captures. Like every object it has a prototype,
//! `Function.prototype`, and properties.
//!
//! A function declaration or expression is a constructor: `new` calls it with a new object whose prototype is the
//! function's `prototype` property, an object made on first use. Arrows, methods and built-in methods are no
//! constructors and have no `prototype`. A bound function, made by `bind`, calls its target with a fixed `this` and
//! leading arguments.
//!
//! A cell is a heap slot that holds the value of one captured variable. The frame that declares the variable and every
//! function object that captures it point to the same cell, so a write through one is seen through all.

use crate::array::to_length;
use crate::convert::to_string;
use crate::error::JsError;
use crate::exception::raise_error;
use crate::object::{
    Object, ObjectData, ObjectHeader, ObjectKind, PropertyKey, function_prototype, object_prototype,
};
use crate::print::class_name;
use crate::string::JsString;
use crate::value::{Kind, Value};

/// The compiled code of a function. It receives the function object it was called through, the `this` value of the
/// call and the arguments; it reads a parameter beyond `count` as `undefined`.
pub type Code = unsafe extern "C" fn(
    callee: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
) -> Value;

/// The most arguments `apply` passes; V8 throws the same RangeError above it.
const MAX_APPLY_ARGUMENTS: f64 = 134_217_728.0;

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
    constructor: bool,
    /// Whether the `prototype` property is still to be made, on its first use.
    lazy_prototype: std::cell::Cell<bool>,
    bound: Option<&'static Bound>,
}

/// What a bound function calls: its target, with `this` and `arguments` in front of the arguments of the call.
#[derive(Debug)]
struct Bound {
    target: &'static Function,
    this: Value,
    arguments: Box<[Value]>,
}

/// A pointer to the heap slot of a captured variable.
pub type Cell = *mut Value;

/// Allocates a cell holding `value`. It is never freed.
pub fn new_cell(value: Value) -> Cell {
    Box::leak(Box::new(value))
}

/// The fields of a new function besides its header and properties.
struct Parts {
    code: Code,
    name: JsString,
    length: usize,
    source: JsString,
    captures: Vec<Cell>,
    constructor: bool,
    bound: Option<&'static Bound>,
}

impl Function {
    /// Allocates a function object that captures nothing and is no constructor. It is never freed.
    pub fn new(code: Code, name: JsString, length: usize, source: JsString) -> &'static Function {
        Function::closure(code, name, length, source, Vec::new(), false)
    }

    /// Allocates a built-in method, whose source text is `function name() { [native code] }` and which is no
    /// constructor. It is never freed.
    pub fn native(code: Code, name: &str, length: usize) -> &'static Function {
        Function::allocate(
            Some(function_prototype()),
            native_parts(code, name, length, false),
            false,
        )
    }

    /// Allocates a built-in constructor. Defining its `prototype` property is up to the caller. It is never freed.
    pub(crate) fn native_constructor(code: Code, name: &str, length: usize) -> &'static Function {
        Function::allocate(
            Some(function_prototype()),
            native_parts(code, name, length, true),
            false,
        )
    }

    /// Allocates a compiled function that holds the cells of its captured variables. A constructor gets its
    /// `prototype` property when it is first used. It is never freed.
    pub fn closure(
        code: Code,
        name: JsString,
        length: usize,
        source: JsString,
        captures: Vec<Cell>,
        constructor: bool,
    ) -> &'static Function {
        let parts = Parts {
            code,
            name,
            length,
            source,
            captures,
            constructor,
            bound: None,
        };
        Function::allocate(Some(function_prototype()), parts, constructor)
    }

    /// `target.bind(this, ...arguments)`: a function named `bound <name>` that calls `target` with `this` and the
    /// arguments in front of its own. It has the prototype of its target, is a constructor when the target is one,
    /// and has no `prototype` property. It is never freed.
    pub fn bind(target: &'static Function, this: Value, arguments: &[Value]) -> &'static Function {
        let name: Vec<u16> = "bound "
            .encode_utf16()
            .chain(target.name().code_units())
            .collect();
        let bound = Box::leak(Box::new(Bound {
            target,
            this,
            arguments: arguments.into(),
        }));
        let parts = Parts {
            code: call_bound,
            name: JsString::from_utf16(&name),
            length: target.length.saturating_sub(arguments.len()),
            source: JsString::new("function () { [native code] }"),
            captures: Vec::new(),
            constructor: target.constructor,
            bound: Some(bound),
        };
        Function::allocate(target.header.prototype(), parts, false)
    }

    fn allocate(
        prototype: Option<&'static ObjectHeader>,
        parts: Parts,
        lazy_prototype: bool,
    ) -> &'static Function {
        Box::leak(Box::new(Function {
            header: ObjectHeader::new(ObjectKind::Function),
            data: ObjectData::new(prototype),
            code: parts.code,
            name: std::cell::Cell::new(parts.name),
            source: parts.source,
            length: parts.length,
            captures: Box::leak(parts.captures.into_boxed_slice()),
            constructor: parts.constructor,
            lazy_prototype: std::cell::Cell::new(lazy_prototype),
            bound: parts.bound,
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

    /// Makes the `prototype` property of a constructor before `key` is first looked up: a new object whose hidden
    /// `constructor` is the function. The property itself is hidden too.
    pub(crate) fn prepare_property(&'static self, key: PropertyKey) {
        if self.lazy_prototype.get() && key.string().eq_ascii("prototype") {
            self.lazy_prototype.set(false);
            let prototype = Object::new().header();
            prototype.define_hidden(key_of("constructor"), self.as_value());
            self.header
                .define_hidden(key_of("prototype"), prototype.as_value());
        }
    }

    /// Whether the own property `key` can't be deleted: the `prototype` of a constructor that is not bound.
    pub(crate) fn is_permanent(&self, key: PropertyKey) -> bool {
        self.constructor && self.bound.is_none() && key.string().eq_ascii("prototype")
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

    /// Whether `new` can call the function.
    pub fn is_constructor(&self) -> bool {
        self.constructor
    }

    /// The function a bound function calls in the end; any other function itself.
    pub fn bound_target(&'static self) -> &'static Function {
        let mut function = self;
        while let Some(bound) = function.bound {
            function = bound.target;
        }
        function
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

    /// `new F(...arguments)` for a constructor. A bound function constructs its target with its bound arguments in
    /// front. Any other function is called with a new object whose prototype is the function's `prototype` property,
    /// or `Object.prototype` when that is no object. The result is what the function returns when that is an object,
    /// otherwise the new object, and [`Value::EXCEPTION`] when the function throws.
    pub fn construct(&'static self, arguments: &[Value]) -> Value {
        debug_assert!(self.constructor, "only a constructor is constructed");
        if let Some(bound) = self.bound {
            let all: Vec<Value> = bound.arguments.iter().chain(arguments).copied().collect();
            return bound.target.construct(&all);
        }
        let prototype = self
            .header
            .get(key_of("prototype"), self.as_value())
            .as_object()
            .unwrap_or_else(object_prototype);
        let object = Object::with_prototype(Some(prototype)).as_value();
        let result = unsafe { self.call_with_this(object, arguments.as_ptr(), arguments.len()) };
        if result == Value::EXCEPTION || result.as_object().is_some() {
            result
        } else {
            object
        }
    }
}

fn key_of(text: &str) -> PropertyKey {
    PropertyKey::new(JsString::new(text))
}

fn native_parts(code: Code, name: &str, length: usize, constructor: bool) -> Parts {
    Parts {
        code,
        name: JsString::new(name),
        length,
        source: JsString::new(&format!("function {name}() {{ [native code] }}")),
        captures: Vec::new(),
        constructor,
        bound: None,
    }
}

/// Gives `Function.prototype`, which is being made, its methods `call`, `apply` and `bind`. They are made with the
/// prototype passed in, because `function_prototype()` can't be read while it is being made.
pub(crate) fn install_methods(prototype: &'static ObjectHeader) {
    let methods: [(&str, Code, usize); 3] = [
        ("call", function_call, 1),
        ("apply", function_apply, 2),
        ("bind", function_bind, 1),
    ];
    for (name, code, length) in methods {
        let method = Function::allocate(
            Some(prototype),
            native_parts(code, name, length, false),
            false,
        );
        prototype.define_hidden(key_of(name), method.as_value());
    }
}

/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0.
unsafe fn argument_slice<'a>(arguments: *const Value, count: usize) -> &'a [Value] {
    if count == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(arguments, count) }
    }
}

/// The first argument, which `call` and `bind` take as `this`, and the rest.
fn split_this(arguments: &[Value]) -> (Value, &[Value]) {
    match arguments.split_first() {
        Some((first, rest)) => (*first, rest),
        None => (Value::UNDEFINED, &[]),
    }
}

/// The code of every bound function.
unsafe extern "C" fn call_bound(
    callee: Value,
    _: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    let bound = callee
        .as_function()
        .and_then(|function| function.bound)
        .expect("only bound functions run this code");
    let all: Vec<Value> = bound
        .arguments
        .iter()
        .chain(unsafe { argument_slice(arguments, count) })
        .copied()
        .collect();
    unsafe {
        bound
            .target
            .call_with_this(bound.this, all.as_ptr(), all.len())
    }
}

/// `Function.prototype.call(thisArg, ...arguments)`.
unsafe extern "C" fn function_call(
    _: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    let Some(function) = this.as_function() else {
        return raise_error(called_on_non_function("call", this));
    };
    let (this_argument, rest) = split_this(unsafe { argument_slice(arguments, count) });
    unsafe { function.call_with_this(this_argument, rest.as_ptr(), rest.len()) }
}

/// `Function.prototype.apply(thisArg, argArray)`: the arguments are the elements of an array-like object, none for
/// `undefined` or `null`.
unsafe extern "C" fn function_apply(
    _: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    let Some(function) = this.as_function() else {
        return raise_error(called_on_non_function("apply", this));
    };
    let arguments = unsafe { argument_slice(arguments, count) };
    let this_argument = arguments.first().copied().unwrap_or(Value::UNDEFINED);
    let list = arguments.get(1).copied().unwrap_or(Value::UNDEFINED);
    let list = match list.kind() {
        Kind::Undefined | Kind::Null => Vec::new(),
        _ => match list_from_array_like(list) {
            Ok(list) => list,
            Err(error) => return raise_error(error),
        },
    };
    unsafe { function.call_with_this(this_argument, list.as_ptr(), list.len()) }
}

/// `Function.prototype.bind(thisArg, ...arguments)`.
unsafe extern "C" fn function_bind(
    _: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    let Some(function) = this.as_function() else {
        return raise_error(JsError::TypeError(
            "Bind must be called on a function".to_owned(),
        ));
    };
    let (this_argument, rest) = split_this(unsafe { argument_slice(arguments, count) });
    Function::bind(function, this_argument, rest).as_value()
}

/// ECMAScript CreateListFromArrayLike: the values at the indices below the object's `length`.
fn list_from_array_like(value: Value) -> Result<Vec<Value>, JsError> {
    let Some(object) = value.as_object() else {
        return Err(JsError::TypeError(
            "CreateListFromArrayLike called on non-object".to_owned(),
        ));
    };
    let length = to_length(object.get(key_of("length"), value));
    if length > MAX_APPLY_ARGUMENTS {
        return Err(JsError::RangeError("Invalid array length".to_owned()));
    }
    let length = length as u32;
    let mut list = Vec::with_capacity(length as usize);
    for index in 0..length {
        let element = object.as_array().and_then(|array| array.element(index));
        list.push(element.unwrap_or_else(|| object.get(PropertyKey::from_index(index), value)));
    }
    Ok(list)
}

/// V8's TypeError for `call` or `apply` on a value that is not a function.
fn called_on_non_function(method: &str, this: Value) -> JsError {
    let (text, kind) = match this.kind() {
        Kind::Undefined => ("undefined".to_owned(), "undefined"),
        Kind::Null => ("null".to_owned(), "null"),
        Kind::Boolean(_) => (to_string(this).to_string_lossy(), "a boolean"),
        Kind::Int32(_) | Kind::Double(_) => (to_string(this).to_string_lossy(), "a number"),
        Kind::String(_) => (to_string(this).to_string_lossy(), "a string"),
        Kind::HeapPointer(_) => {
            let text = match this.as_object() {
                Some(object) if object.as_array().is_some() => "[object Array]".to_owned(),
                Some(object) => class_name(object)
                    .map_or_else(|| "[object Object]".to_owned(), |name| format!("#<{name}>")),
                None => "[object Object]".to_owned(),
            };
            (text, "an object")
        }
    };
    JsError::TypeError(format!(
        "Function.prototype.{method} was called on {text}, which is {kind} and not a function"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exception::take_exception;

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

    /// Returns `[this, ...arguments]` as an array.
    unsafe extern "C" fn this_and_arguments(
        _: Value,
        this: Value,
        arguments: *const Value,
        count: usize,
    ) -> Value {
        let mut values = vec![this];
        values.extend_from_slice(unsafe { argument_slice(arguments, count) });
        crate::array::Array::from_values(&values).as_value()
    }

    /// Sets `this.x = 1` and returns its first argument.
    unsafe extern "C" fn set_x(
        _: Value,
        this: Value,
        arguments: *const Value,
        count: usize,
    ) -> Value {
        crate::ops::set_property(
            this,
            Value::from_string(JsString::new("x")),
            Value::from_i32(1),
        )
        .expect("this is an object");
        unsafe { argument_slice(arguments, count) }
            .first()
            .copied()
            .unwrap_or(Value::UNDEFINED)
    }

    fn get(object: Value, name: &str) -> Value {
        crate::ops::get_property(object, Value::from_string(JsString::new(name)))
            .expect("an object")
    }

    fn elements(value: Value) -> Vec<Value> {
        let array = value
            .as_object()
            .and_then(|object| object.as_array())
            .expect("an array");
        (0..array.length())
            .map(|index| array.element(index).unwrap_or(Value::UNDEFINED))
            .collect()
    }

    fn constructor(code: Code, name: &str) -> &'static Function {
        Function::closure(
            code,
            JsString::new(name),
            1,
            JsString::new(""),
            Vec::new(),
            true,
        )
    }

    /// Calls the method of `Function.prototype` named `name` on `this` with the arguments.
    fn call_method(name: &str, this: Value, arguments: &[Value]) -> Value {
        let method = get(function_prototype().as_value(), name)
            .as_function()
            .expect("a method");
        unsafe { method.call_with_this(this, arguments.as_ptr(), arguments.len()) }
    }

    fn thrown() -> String {
        crate::exception::uncaught_text(take_exception().expect("an exception is pending"))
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
            false,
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

    #[test]
    fn a_constructor_has_a_prototype_whose_constructor_is_the_function() {
        let function = constructor(return_this, "F");
        let prototype = get(function.as_value(), "prototype");

        assert!(prototype.as_object().is_some());
        assert_eq!(get(prototype, "constructor"), function.as_value());
        assert_eq!(get(function.as_value(), "prototype"), prototype);
        assert!(function.header().own_properties().is_empty());
        assert!(prototype.as_object().unwrap().own_properties().is_empty());
        assert!(!function.header().delete(key_of("prototype")));
    }

    #[test]
    fn arrows_methods_and_built_in_methods_have_no_prototype() {
        let method = Function::new(return_this, JsString::new("m"), 0, JsString::new(""));
        let native = Function::native(return_this, "push", 1);

        for function in [method, native] {
            assert!(!function.is_constructor());
            assert_eq!(get(function.as_value(), "prototype"), Value::UNDEFINED);
        }
    }

    #[test]
    fn construct_passes_a_new_object_with_the_prototype_as_this() {
        let function = constructor(set_x, "F");
        let prototype = get(function.as_value(), "prototype");

        let object = function.construct(&[Value::from_i32(5)]);

        let header = object.as_object().expect("an object");
        assert!(std::ptr::eq(
            header.prototype().unwrap(),
            prototype.as_object().unwrap()
        ));
        assert_eq!(get(object, "x"), Value::from_i32(1));
    }

    #[test]
    fn construct_returns_an_object_result_and_ignores_any_other() {
        let function = constructor(set_x, "F");
        let result = Object::new().as_value();

        assert_eq!(function.construct(&[result]), result);
        let ignored = function.construct(&[Value::from_i32(5)]);
        assert!(ignored.as_object().is_some());
    }

    #[test]
    fn construct_uses_object_prototype_when_prototype_is_no_object() {
        let function = constructor(set_x, "F");
        crate::ops::set_property(
            function.as_value(),
            Value::from_string(JsString::new("prototype")),
            Value::from_i32(1),
        )
        .expect("a function has properties");

        let object = function.construct(&[]);

        assert!(std::ptr::eq(
            object.as_object().unwrap().prototype().unwrap(),
            object_prototype()
        ));
    }

    #[test]
    fn call_passes_its_first_argument_as_this_and_the_rest_as_arguments() {
        let function = Function::native(this_and_arguments, "f", 0).as_value();

        let result = call_method(
            "call",
            function,
            &[Value::TRUE, Value::from_i32(1), Value::from_i32(2)],
        );
        assert_eq!(
            elements(result),
            [Value::TRUE, Value::from_i32(1), Value::from_i32(2)]
        );
        assert_eq!(
            elements(call_method("call", function, &[])),
            [Value::UNDEFINED]
        );
    }

    #[test]
    fn apply_spreads_an_array_like_and_passes_nothing_for_undefined_or_null() {
        let function = Function::native(this_and_arguments, "f", 0).as_value();
        let array = crate::array::Array::from_values(&[Value::from_i32(1), Value::HOLE]).as_value();
        let like = Object::new().header();
        like.define(key_of("length"), Value::from_i32(2));
        like.define(key_of("0"), Value::from_i32(7));

        assert_eq!(
            elements(call_method("apply", function, &[Value::NULL, array])),
            [Value::NULL, Value::from_i32(1), Value::UNDEFINED]
        );
        assert_eq!(
            elements(call_method(
                "apply",
                function,
                &[Value::NULL, like.as_value()]
            )),
            [Value::NULL, Value::from_i32(7), Value::UNDEFINED]
        );
        assert_eq!(
            elements(call_method("apply", function, &[Value::TRUE, Value::NULL])),
            [Value::TRUE]
        );
    }

    #[test]
    fn apply_with_a_primitive_or_a_huge_length_throws() {
        let function = Function::native(this_and_arguments, "f", 0).as_value();
        let huge = Object::new().header();
        huge.define(key_of("length"), Value::from_f64(1e9));

        assert_eq!(
            call_method("apply", function, &[Value::NULL, Value::from_i32(5)]),
            Value::EXCEPTION
        );
        assert_eq!(
            thrown(),
            "TypeError: CreateListFromArrayLike called on non-object"
        );
        assert_eq!(
            call_method("apply", function, &[Value::NULL, huge.as_value()]),
            Value::EXCEPTION
        );
        assert_eq!(thrown(), "RangeError: Invalid array length");
    }

    #[test]
    fn call_and_apply_on_a_value_that_is_not_a_function_throw_like_v8() {
        let cases = [
            (Value::UNDEFINED, "undefined, which is undefined"),
            (Value::NULL, "null, which is null"),
            (Value::from_i32(5), "5, which is a number"),
            (Value::TRUE, "true, which is a boolean"),
            (
                Value::from_string(JsString::new("ab")),
                "ab, which is a string",
            ),
            (Object::new().as_value(), "#<Object>, which is an object"),
            (
                Object::with_prototype(None).as_value(),
                "[object Object], which is an object",
            ),
            (
                crate::array::Array::from_values(&[]).as_value(),
                "[object Array], which is an object",
            ),
        ];
        for (this, text) in cases {
            assert_eq!(call_method("call", this, &[]), Value::EXCEPTION);
            assert_eq!(
                thrown(),
                format!(
                    "TypeError: Function.prototype.call was called on {text} and not a function"
                )
            );
        }
        assert_eq!(call_method("apply", Value::NULL, &[]), Value::EXCEPTION);
        assert_eq!(
            thrown(),
            "TypeError: Function.prototype.apply was called on null, which is null and not a function"
        );
    }

    #[test]
    fn bind_fixes_this_and_leading_arguments() {
        let target = Function::new(this_and_arguments, JsString::new("f"), 3, JsString::new(""));
        let bound = call_method(
            "bind",
            target.as_value(),
            &[Value::TRUE, Value::from_i32(1)],
        );
        let function = bound.as_function().expect("a function");

        let arguments = [Value::from_i32(2)];
        let result = unsafe { function.call_with_this(Value::NULL, arguments.as_ptr(), 1) };

        assert_eq!(
            elements(result),
            [Value::TRUE, Value::from_i32(1), Value::from_i32(2)]
        );
        assert!(function.name().eq_ascii("bound f"));
        assert_eq!(function.length(), 2);
        assert!(function.source().eq_ascii("function () { [native code] }"));
        assert!(std::ptr::eq(function.bound_target(), target));
        assert!(!function.is_constructor());
        assert_eq!(get(bound, "prototype"), Value::UNDEFINED);
    }

    #[test]
    fn a_bound_constructor_constructs_its_target_with_the_bound_arguments() {
        let target = constructor(this_and_arguments, "F");
        let bound = Function::bind(target, Value::TRUE, &[Value::from_i32(1)]);
        let prototype = get(target.as_value(), "prototype");

        let result = bound.construct(&[Value::from_i32(2)]);

        let values = elements(result);
        assert_eq!(values[1..], [Value::from_i32(1), Value::from_i32(2)]);
        let this = values[0].as_object().expect("a new object");
        assert!(std::ptr::eq(
            this.prototype().unwrap(),
            prototype.as_object().unwrap()
        ));
        assert_eq!(
            Function::bind(bound, Value::NULL, &[Value::NULL; 5]).length(),
            0
        );
    }

    #[test]
    fn bind_on_a_value_that_is_not_a_function_throws() {
        assert_eq!(
            call_method("bind", Value::from_i32(5), &[]),
            Value::EXCEPTION
        );
        assert_eq!(thrown(), "TypeError: Bind must be called on a function");
    }
}
