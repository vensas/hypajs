use crate::value::{Kind, Value};

/// The result of `typeof`. The runtime has no string values yet, so the operator returns this instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TypeOf {
    Undefined = 0,
    Object = 1,
    Boolean = 2,
    Number = 3,
}

impl TypeOf {
    pub const fn as_str(self) -> &'static str {
        match self {
            TypeOf::Undefined => "undefined",
            TypeOf::Object => "object",
            TypeOf::Boolean => "boolean",
            TypeOf::Number => "number",
        }
    }
}

/// ECMAScript ToNumber. Heap kinds do not exist yet, so a heap pointer converts to NaN.
pub fn to_number(value: Value) -> f64 {
    match value.kind() {
        Kind::Undefined | Kind::HeapPointer(_) => f64::NAN,
        Kind::Null => 0.0,
        Kind::Boolean(value) => f64::from(u8::from(value)),
        Kind::Int32(value) => f64::from(value),
        Kind::Double(value) => value,
    }
}

/// ECMAScript ToBoolean. Heap kinds do not exist yet, so a heap pointer converts to `true`.
pub fn to_boolean(value: Value) -> bool {
    match value.kind() {
        Kind::Undefined | Kind::Null => false,
        Kind::Boolean(value) => value,
        Kind::Int32(value) => value != 0,
        Kind::Double(value) => value != 0.0 && !value.is_nan(),
        Kind::HeapPointer(_) => true,
    }
}

/// ECMAScript `typeof`. Heap kinds do not exist yet, so a heap pointer is an object.
pub fn type_of(value: Value) -> TypeOf {
    match value.kind() {
        Kind::Undefined => TypeOf::Undefined,
        Kind::Null | Kind::HeapPointer(_) => TypeOf::Object,
        Kind::Boolean(_) => TypeOf::Boolean,
        Kind::Int32(_) | Kind::Double(_) => TypeOf::Number,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::NonNull;

    fn heap_value(target: &mut u8) -> Value {
        Value::from_heap_ptr(NonNull::from(target)).unwrap()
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

    #[test]
    fn heap_pointer_converts_as_an_opaque_object() {
        let mut target = 0_u8;
        let value = heap_value(&mut target);

        assert!(to_number(value).is_nan());
        assert!(to_boolean(value));
        assert_eq!(type_of(value), TypeOf::Object);
    }
}
