use crate::array::join;
use crate::parse::string_to_number;
use crate::print::number_to_string;
use crate::string::{JsString, StaticString};
use crate::value::{Kind, Value};

static UNDEFINED: StaticString<9> = StaticString::new(b"undefined");
static NULL: StaticString<4> = StaticString::new(b"null");
static TRUE: StaticString<4> = StaticString::new(b"true");
static FALSE: StaticString<5> = StaticString::new(b"false");
static OBJECT: StaticString<6> = StaticString::new(b"object");
static BOOLEAN: StaticString<7> = StaticString::new(b"boolean");
static NUMBER: StaticString<6> = StaticString::new(b"number");
static STRING: StaticString<6> = StaticString::new(b"string");
static FUNCTION: StaticString<8> = StaticString::new(b"function");

/// The result of `typeof`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TypeOf {
    Undefined = 0,
    Object = 1,
    Boolean = 2,
    Number = 3,
    String = 4,
    Function = 5,
}

impl TypeOf {
    pub const fn as_str(self) -> &'static str {
        match self {
            TypeOf::Undefined => "undefined",
            TypeOf::Object => "object",
            TypeOf::Boolean => "boolean",
            TypeOf::Number => "number",
            TypeOf::String => "string",
            TypeOf::Function => "function",
        }
    }

    pub fn as_js_string(self) -> JsString {
        match self {
            TypeOf::Undefined => UNDEFINED.get(),
            TypeOf::Object => OBJECT.get(),
            TypeOf::Boolean => BOOLEAN.get(),
            TypeOf::Number => NUMBER.get(),
            TypeOf::String => STRING.get(),
            TypeOf::Function => FUNCTION.get(),
        }
    }
}

/// ECMAScript ToNumber. An object converts to the number of its ToString: NaN for a function or `[object Object]`,
/// and the number of the joined elements for an array, so `+[]` is 0 and `+[7]` is 7.
pub fn to_number(value: Value) -> f64 {
    match value.kind() {
        Kind::String(string) => string_to_number(&string.to_string_lossy()),
        Kind::HeapPointer(_) => string_to_number(&to_string(value).to_string_lossy()),
        Kind::Undefined => f64::NAN,
        Kind::Null => 0.0,
        Kind::Boolean(value) => f64::from(u8::from(value)),
        Kind::Int32(value) => f64::from(value),
        Kind::Double(value) => value,
    }
}

/// ECMAScript ToUint32: the number truncated and wrapped modulo 2^32; NaN and the infinities give 0.
pub fn to_uint32(value: Value) -> u32 {
    if let Kind::Int32(number) = value.kind() {
        return number as u32;
    }
    let number = to_number(value);
    if !number.is_finite() {
        return 0;
    }
    number.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// ECMAScript ToInt32: ToUint32 read as a signed two's complement number.
pub fn to_int32(value: Value) -> i32 {
    to_uint32(value) as i32
}

/// ECMAScript ToBoolean. Every object converts to `true`.
pub fn to_boolean(value: Value) -> bool {
    match value.kind() {
        Kind::Undefined | Kind::Null => false,
        Kind::Boolean(value) => value,
        Kind::Int32(value) => value != 0,
        Kind::Double(value) => value != 0.0 && !value.is_nan(),
        Kind::String(string) => !string.is_empty(),
        Kind::HeapPointer(_) => true,
    }
}

/// ECMAScript ToString. A function converts to its source text, an array to its elements joined with `,` and any
/// other object to `[object Object]`; an object's own `toString` is not called yet.
pub fn to_string(value: Value) -> JsString {
    match value.kind() {
        Kind::String(string) => string,
        Kind::Undefined => UNDEFINED.get(),
        Kind::Null => NULL.get(),
        Kind::Boolean(true) => TRUE.get(),
        Kind::Boolean(false) => FALSE.get(),
        Kind::Int32(number) => JsString::new(&number.to_string()),
        Kind::Double(number) => JsString::new(&number_to_string(number)),
        Kind::HeapPointer(_) => {
            let object = value.as_object();
            if let Some(function) = value.as_function() {
                function.source()
            } else if let Some(array) = object.and_then(|object| object.as_array()) {
                join(array)
            } else {
                JsString::new("[object Object]")
            }
        }
    }
}

/// ECMAScript `typeof`.
pub fn type_of(value: Value) -> TypeOf {
    match value.kind() {
        Kind::Undefined => TypeOf::Undefined,
        Kind::HeapPointer(_) if value.as_function().is_some() => TypeOf::Function,
        Kind::Null | Kind::HeapPointer(_) => TypeOf::Object,
        Kind::Boolean(_) => TypeOf::Boolean,
        Kind::Int32(_) | Kind::Double(_) => TypeOf::Number,
        Kind::String(_) => TypeOf::String,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::Array;
    use crate::function::Function;
    use crate::object::Object;

    fn heap_value() -> Value {
        Object::new().as_value()
    }

    unsafe extern "C" fn no_code(_: Value, _: Value, _: *const Value, _: usize) -> Value {
        Value::UNDEFINED
    }

    fn function_value() -> Value {
        Function::new(
            no_code,
            JsString::new("f"),
            0,
            JsString::new("function f() {}"),
        )
        .as_value()
    }

    #[test]
    fn to_number_matches_the_ecmascript_table() {
        assert!(to_number(Value::UNDEFINED).is_nan());
        assert_eq!(to_number(Value::NULL), 0.0);
        assert!(to_number(Value::NULL).is_sign_positive());
        assert_eq!(to_number(Value::TRUE), 1.0);
        assert_eq!(to_number(Value::FALSE), 0.0);
        assert!(to_number(Value::FALSE).is_sign_positive());
        assert_eq!(to_number(Value::from_i32(-7)), -7.0);
        assert_eq!(to_number(Value::from_i32(i32::MIN)), -2_147_483_648.0);
        assert_eq!(to_number(Value::from_f64(1.5)), 1.5);
        assert_eq!(to_number(Value::from_f64(f64::INFINITY)), f64::INFINITY);
        assert!(to_number(Value::from_f64(-0.0)).is_sign_negative());
        assert!(to_number(Value::from_f64(f64::NAN)).is_nan());
    }

    #[test]
    fn to_boolean_matches_the_ecmascript_table() {
        assert!(!to_boolean(Value::UNDEFINED));
        assert!(!to_boolean(Value::NULL));
        assert!(to_boolean(Value::TRUE));
        assert!(!to_boolean(Value::FALSE));
        assert!(!to_boolean(Value::from_i32(0)));
        assert!(to_boolean(Value::from_i32(1)));
        assert!(to_boolean(Value::from_i32(-1)));
        assert!(!to_boolean(Value::from_f64(0.0)));
        assert!(!to_boolean(Value::from_f64(-0.0)));
        assert!(!to_boolean(Value::from_f64(f64::NAN)));
        assert!(to_boolean(Value::from_f64(0.5)));
        assert!(to_boolean(Value::from_f64(f64::INFINITY)));
        assert!(to_boolean(Value::from_f64(f64::NEG_INFINITY)));
    }

    #[test]
    fn typeof_matches_the_ecmascript_table() {
        assert_eq!(type_of(Value::UNDEFINED).as_str(), "undefined");
        assert_eq!(type_of(Value::NULL).as_str(), "object");
        assert_eq!(type_of(Value::TRUE).as_str(), "boolean");
        assert_eq!(type_of(Value::FALSE).as_str(), "boolean");
        assert_eq!(type_of(Value::from_i32(3)).as_str(), "number");
        assert_eq!(type_of(Value::from_f64(3.5)).as_str(), "number");
        assert_eq!(type_of(Value::from_f64(f64::NAN)).as_str(), "number");
        assert_eq!(type_of(Value::from_f64(f64::INFINITY)).as_str(), "number");
    }

    fn string(text: &str) -> Value {
        Value::from_string(JsString::new(text))
    }

    #[track_caller]
    fn assert_to_string(value: Value, expected: &str) {
        assert_eq!(to_string(value).to_string_lossy(), expected);
    }

    #[test]
    fn strings_convert_with_string_to_number_and_by_emptiness() {
        assert_eq!(to_number(string(" 12 ")), 12.0);
        assert_eq!(to_number(string("0x10")), 16.0);
        assert_eq!(to_number(string("")), 0.0);
        assert!(to_number(string("1px")).is_nan());
        assert!(to_number(string("-0")).is_sign_negative());
        assert!(to_boolean(string(" ")));
        assert!(to_boolean(string("0")));
        assert!(!to_boolean(string("")));
        assert_eq!(type_of(string("")), TypeOf::String);
    }

    #[test]
    fn to_string_matches_the_ecmascript_table() {
        assert_to_string(Value::UNDEFINED, "undefined");
        assert_to_string(Value::NULL, "null");
        assert_to_string(Value::TRUE, "true");
        assert_to_string(Value::FALSE, "false");
        assert_to_string(Value::from_i32(-42), "-42");
        assert_to_string(Value::from_f64(-0.0), "0");
        assert_to_string(Value::from_f64(1.5e21), "1.5e+21");
        assert_to_string(Value::from_f64(f64::NAN), "NaN");
        assert_to_string(string("s\u{e9}"), "s\u{e9}");

        let text = JsString::new("same");
        assert_eq!(to_string(Value::from_string(text)), text);
    }

    #[test]
    fn typeof_names_are_strings() {
        for kind in [
            TypeOf::Undefined,
            TypeOf::Object,
            TypeOf::Boolean,
            TypeOf::Number,
            TypeOf::String,
            TypeOf::Function,
        ] {
            assert!(kind.as_js_string().eq_ascii(kind.as_str()));
        }
    }

    #[test]
    fn an_object_converts_as_a_plain_object() {
        let value = heap_value();

        assert!(to_number(value).is_nan());
        assert!(to_boolean(value));
        assert_eq!(type_of(value), TypeOf::Object);
        assert_to_string(value, "[object Object]");
    }

    #[test]
    fn a_function_is_a_function_that_converts_to_its_source() {
        let value = function_value();

        assert!(to_number(value).is_nan());
        assert!(to_boolean(value));
        assert_eq!(type_of(value), TypeOf::Function);
        assert_to_string(value, "function f() {}");
    }

    #[test]
    fn an_array_converts_through_its_joined_elements() {
        let array = Array::from_values(&[Value::from_i32(1), string("2")]).as_value();
        let single = Array::from_values(&[Value::from_i32(7)]).as_value();
        let empty = Array::from_values(&[]).as_value();

        assert_to_string(array, "1,2");
        assert!(to_number(array).is_nan());
        assert_eq!(to_number(single), 7.0);
        assert_eq!(to_number(empty), 0.0);
        assert!(to_boolean(empty));
        assert_eq!(type_of(array), TypeOf::Object);
    }
}
