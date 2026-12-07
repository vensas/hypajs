use hypajs_runtime::{
    JsString, TypeOf, Value, hypajs_add, hypajs_argument, hypajs_call, hypajs_call_method,
    hypajs_capture, hypajs_catch, hypajs_console_log, hypajs_construct,
    hypajs_define_named_property, hypajs_define_property, hypajs_delete_property, hypajs_div,
    hypajs_error_constructor, hypajs_get_property, hypajs_greater_equal, hypajs_greater_than,
    hypajs_has_property, hypajs_init_prototype, hypajs_instance_of, hypajs_iterate,
    hypajs_iterator_step, hypajs_iterator_value, hypajs_less_equal, hypajs_less_than,
    hypajs_loose_equals, hypajs_module_this, hypajs_mul, hypajs_neg, hypajs_new_array,
    hypajs_new_cell, hypajs_new_function, hypajs_new_object, hypajs_object_prototype, hypajs_rem,
    hypajs_set_property, hypajs_sloppy_this, hypajs_strict_equals, hypajs_sub, hypajs_throw,
    hypajs_throw_not_defined, hypajs_throw_tdz, hypajs_to_boolean, hypajs_to_number,
    hypajs_to_number_value, hypajs_to_string, hypajs_typeof, hypajs_typeof_value,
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

#[test]
fn unary_plus_keeps_int32_and_converts_other_kinds() {
    let to_number_value: Unary<Value> = hypajs_to_number_value;

    assert_eq!(to_number_value(int(7)), int(7));
    assert_eq!(to_number_value(Value::TRUE), Value::from_f64(1.0));
    assert_eq!(to_number_value(Value::NULL), Value::from_f64(0.0));
    assert_eq!(to_number_value(Value::UNDEFINED), Value::from_f64(f64::NAN));
    assert_eq!(
        to_number_value(Value::from_f64(-0.0)),
        Value::from_f64(-0.0)
    );
}

#[test]
fn console_log_with_no_values_and_a_null_pointer_does_not_crash() {
    let console_log: unsafe extern "C" fn(*const Value, usize) = hypajs_console_log;
    let values = [int(1), Value::NULL];

    unsafe {
        console_log(std::ptr::null(), 0);
        console_log(values.as_ptr(), values.len());
    }
}

fn string(text: &str) -> Value {
    Value::from_string(JsString::new(text))
}

#[track_caller]
fn assert_text(value: Value, expected: &str) {
    let text = value.as_string().expect("the value is a string");
    assert_eq!(text.to_string_lossy(), expected);
}

#[test]
fn exported_string_operations_use_the_c_abi() {
    let to_string: Unary<Value> = hypajs_to_string;
    let type_of: Unary<Value> = hypajs_typeof_value;
    let get_property: Binary<Value> = hypajs_get_property;

    assert_text(to_string(Value::from_f64(-1.5)), "-1.5");
    assert_text(type_of(string("")), "string");
    assert_text(type_of(Value::NULL), "object");
    assert_text(hypajs_add(string("a"), int(1)), "a1");
    assert_eq!(get_property(string("abc"), string("length")), int(3));
    assert_text(get_property(string("abc"), int(1)), "b");
    assert_eq!(type_of(string("x")).to_bits() >> 48, 0xFFFE);
    assert!(hypajs_strict_equals(string("ab"), string("ab")));
    assert!(hypajs_less_than(string("a"), string("b")));
    assert_eq!(hypajs_typeof(string("")), TypeOf::String);
}

#[test]
fn console_log_prints_string_values() {
    let values = [string("%s!"), string("\u{e9}")];

    unsafe { hypajs_console_log(values.as_ptr(), values.len()) };
}

unsafe extern "C" fn second_argument(
    callee: Value,
    _: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    assert_eq!(hypajs_typeof(callee), TypeOf::Function);
    if count < 2 {
        return Value::UNDEFINED;
    }
    unsafe { *arguments.add(1) }
}

#[test]
fn a_function_made_through_the_c_abi_is_called_with_its_arguments() {
    let new_function: unsafe extern "C" fn(_, Value, usize, Value, _, usize, bool) -> Value =
        hypajs_new_function;
    let function = unsafe {
        new_function(
            second_argument,
            string("f"),
            2,
            string("function f(a, b) {}"),
            std::ptr::null(),
            0,
            true,
        )
    };
    let arguments = [int(1), int(2), int(3)];
    let text = "f";

    let call = |count: usize| unsafe {
        hypajs_call(
            function,
            arguments.as_ptr(),
            count,
            text.as_ptr(),
            text.len(),
        )
    };

    assert_eq!(call(3), int(2));
    assert_eq!(call(1), Value::UNDEFINED);
    assert_text(hypajs_typeof_value(function), "function");
    assert_eq!(get_length(function), int(2));
}

unsafe extern "C" fn read_first_capture(
    callee: Value,
    _: Value,
    _: *const Value,
    _: usize,
) -> Value {
    unsafe { *hypajs_capture(callee, 0) }
}

#[test]
fn a_closure_reads_and_writes_the_cell_it_was_made_with() {
    let cell = hypajs_new_cell(int(1));
    let cells = [cell];
    let closure = unsafe {
        hypajs_new_function(
            read_first_capture,
            string(""),
            0,
            string("() => x"),
            cells.as_ptr(),
            1,
            false,
        )
    };
    let text = "f";
    let call = || unsafe { hypajs_call(closure, std::ptr::null(), 0, text.as_ptr(), text.len()) };

    assert_eq!(call(), int(1));
    unsafe { *cell = int(2) };
    assert_eq!(call(), int(2));
}

#[test]
fn a_function_defined_under_a_computed_key_takes_the_key_as_its_name() {
    let function = unsafe {
        hypajs_new_function(
            read_first_capture,
            string(""),
            0,
            string("() => 3"),
            std::ptr::null(),
            0,
            false,
        )
    };
    let object = hypajs_new_object();
    hypajs_define_named_property(object, int(7), function);

    assert_eq!(hypajs_get_property(object, string("7")), function);
    assert_text(hypajs_get_property(function, string("name")), "7");
}

fn get_length(value: Value) -> Value {
    hypajs_get_property(value, string("length"))
}

#[test]
fn an_argument_beyond_the_count_is_undefined() {
    let arguments = [int(1), int(2)];

    unsafe {
        assert_eq!(hypajs_argument(arguments.as_ptr(), 2, 1), int(2));
        assert_eq!(hypajs_argument(arguments.as_ptr(), 2, 2), Value::UNDEFINED);
        assert_eq!(hypajs_argument(std::ptr::null(), 0, 0), Value::UNDEFINED);
    }
}

#[test]
fn objects_made_through_the_c_abi_read_write_and_delete_properties() {
    let object = hypajs_new_object();
    let parent = hypajs_new_object();
    hypajs_define_property(parent, string("inherited"), int(1));
    hypajs_init_prototype(object, parent);
    hypajs_define_property(object, int(0), int(2));
    assert_eq!(hypajs_set_property(object, string("x"), int(3)), int(3));

    assert_eq!(hypajs_get_property(object, string("inherited")), int(1));
    assert_eq!(hypajs_get_property(object, string("0")), int(2));
    assert_eq!(hypajs_get_property(object, string("x")), int(3));
    assert_eq!(
        hypajs_has_property(string("inherited"), object),
        Value::TRUE
    );
    assert_eq!(hypajs_delete_property(object, string("x")), Value::TRUE);
    assert_eq!(hypajs_has_property(string("x"), object), Value::FALSE);
    assert_eq!(hypajs_typeof(object), TypeOf::Object);

    hypajs_init_prototype(object, int(1));
    assert_eq!(hypajs_get_property(object, string("__proto__")), parent);
    hypajs_init_prototype(object, Value::NULL);
    assert_eq!(
        hypajs_get_property(object, string("__proto__")),
        Value::UNDEFINED
    );
    let prototype = hypajs_object_prototype();
    assert_eq!(hypajs_get_property(parent, string("__proto__")), prototype);
    assert_eq!(
        hypajs_get_property(prototype, string("__proto__")),
        Value::NULL
    );
}

#[test]
fn an_array_made_through_the_c_abi_is_pushed_and_iterated() {
    let values = [int(1), Value::HOLE];
    let array = unsafe { hypajs_new_array(values.as_ptr(), values.len()) };
    let push = hypajs_get_property(array, string("push"));
    let pushed = [int(3)];
    let text = "a.push";

    let length = unsafe {
        hypajs_call_method(
            push,
            array,
            pushed.as_ptr(),
            pushed.len(),
            text.as_ptr(),
            text.len(),
        )
    };
    let iterator = unsafe { hypajs_iterate(array, text.as_ptr(), 1) };
    let mut seen = Vec::new();
    while hypajs_iterator_step(iterator) {
        seen.push(hypajs_iterator_value(iterator));
    }

    assert_eq!(length, int(3));
    assert_eq!(seen, [int(1), Value::UNDEFINED, int(3)]);
    assert_eq!(get_length(array), int(3));
    assert_text(hypajs_to_string(array), "1,,3");
}

fn caught_text(result: Value) -> String {
    assert_eq!(result, Value::EXCEPTION);
    hypajs_runtime::uncaught_text(hypajs_catch())
}

#[test]
fn a_thrown_value_is_pending_until_it_is_caught() {
    hypajs_throw(int(5));

    assert_eq!(hypajs_catch(), int(5));
}

#[test]
fn runtime_errors_are_thrown_as_error_objects() {
    let text = "x";

    assert_eq!(
        caught_text(unsafe { hypajs_call(int(1), std::ptr::null(), 0, text.as_ptr(), 1) }),
        "TypeError: x is not a function"
    );
    assert_eq!(
        caught_text(hypajs_get_property(Value::UNDEFINED, string("a"))),
        "TypeError: Cannot read properties of undefined (reading 'a')"
    );
    assert_eq!(
        caught_text(hypajs_set_property(Value::NULL, string("a"), int(1))),
        "TypeError: Cannot set properties of null (setting 'a')"
    );
    assert_eq!(
        caught_text(hypajs_has_property(string("a"), int(1))),
        "TypeError: Cannot use 'in' operator to search for 'a' in 1"
    );
    assert_eq!(
        caught_text(unsafe { hypajs_iterate(int(1), text.as_ptr(), 1) }),
        "TypeError: x is not iterable"
    );
    unsafe { hypajs_throw_tdz(text.as_ptr(), 1) };
    assert_eq!(
        caught_text(Value::EXCEPTION),
        "ReferenceError: Cannot access 'x' before initialization"
    );
    unsafe { hypajs_throw_not_defined(text.as_ptr(), 1) };
    assert_eq!(
        caught_text(Value::EXCEPTION),
        "ReferenceError: x is not defined"
    );
}

#[test]
fn error_constructors_are_numbered_functions() {
    let text = "TypeError";
    let message = [string("boom")];
    let constructor = hypajs_error_constructor(1);

    let error = unsafe { hypajs_call(constructor, message.as_ptr(), 1, text.as_ptr(), text.len()) };

    assert_eq!(hypajs_typeof(constructor), TypeOf::Function);
    assert_text(
        hypajs_get_property(constructor, string("name")),
        "TypeError",
    );
    assert_text(hypajs_get_property(error, string("name")), "TypeError");
    assert_text(hypajs_get_property(error, string("message")), "boom");
    assert_eq!(hypajs_error_constructor(1), constructor);
}

unsafe extern "C" fn store_first_argument_as_x(
    _: Value,
    this: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    let value = unsafe { hypajs_argument(arguments, count, 0) };
    hypajs_set_property(this, string("x"), value);
    Value::UNDEFINED
}

fn new_constructor(constructor: bool) -> Value {
    unsafe {
        hypajs_new_function(
            store_first_argument_as_x,
            string("F"),
            1,
            string("function F(x) { this.x = x; }"),
            std::ptr::null(),
            0,
            constructor,
        )
    }
}

#[test]
fn new_through_the_c_abi_makes_an_instance_of_the_constructor() {
    let constructor = new_constructor(true);
    let arguments = [int(7)];
    let text = "F";

    let object = unsafe {
        hypajs_construct(
            constructor,
            arguments.as_ptr(),
            1,
            text.as_ptr(),
            text.len(),
        )
    };

    assert_eq!(hypajs_get_property(object, string("x")), int(7));
    assert_eq!(hypajs_instance_of(object, constructor), Value::TRUE);
    assert_eq!(
        hypajs_instance_of(hypajs_new_object(), constructor),
        Value::FALSE
    );
    assert_eq!(hypajs_instance_of(int(1), constructor), Value::FALSE);
}

#[test]
fn new_and_instanceof_throw_type_errors_for_unsuitable_operands() {
    let text = "m";
    let method = new_constructor(false);

    assert_eq!(
        caught_text(unsafe { hypajs_construct(method, std::ptr::null(), 0, text.as_ptr(), 1) }),
        "TypeError: m is not a constructor"
    );
    assert_eq!(
        caught_text(unsafe { hypajs_construct(int(5), std::ptr::null(), 0, text.as_ptr(), 1) }),
        "TypeError: m is not a constructor"
    );
    assert_eq!(
        caught_text(hypajs_instance_of(hypajs_new_object(), int(5))),
        "TypeError: Right-hand side of 'instanceof' is not an object"
    );
    assert_eq!(
        caught_text(hypajs_instance_of(hypajs_new_object(), hypajs_new_object())),
        "TypeError: Right-hand side of 'instanceof' is not callable"
    );
    assert_eq!(
        caught_text(hypajs_instance_of(hypajs_new_object(), method)),
        "TypeError: Function has non-object prototype 'undefined' in instanceof check"
    );
}

#[test]
fn top_level_this_is_one_object_and_sloppy_this_replaces_undefined_and_null() {
    let module_this = hypajs_module_this();
    let global = hypajs_sloppy_this(Value::UNDEFINED);

    assert_eq!(hypajs_module_this(), module_this);
    assert_eq!(hypajs_typeof(module_this), TypeOf::Object);
    assert_eq!(hypajs_sloppy_this(Value::NULL), global);
    assert_eq!(hypajs_typeof(global), TypeOf::Object);
    assert_ne!(global, module_this);
    assert_eq!(hypajs_sloppy_this(int(5)), int(5));
}
