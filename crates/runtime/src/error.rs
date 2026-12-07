//! Errors: the errors the runtime raises, the error objects that represent them, and the constructors `Error`,
//! `TypeError`, `RangeError` and `ReferenceError` with their prototypes.

use std::fmt::{self, Display, Formatter};

use crate::convert::to_string;
use crate::function::Function;
use crate::object::{Object, ObjectHeader, PropertyKey};
use crate::string::JsString;
use crate::value::Value;

/// The error constructors. The number of each is the argument of `hypajs_error_constructor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ErrorKind {
    Error = 0,
    TypeError = 1,
    RangeError = 2,
    ReferenceError = 3,
}

impl ErrorKind {
    pub const ALL: [ErrorKind; 4] = [
        ErrorKind::Error,
        ErrorKind::TypeError,
        ErrorKind::RangeError,
        ErrorKind::ReferenceError,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ErrorKind::Error => "Error",
            ErrorKind::TypeError => "TypeError",
            ErrorKind::RangeError => "RangeError",
            ErrorKind::ReferenceError => "ReferenceError",
        }
    }

    pub fn from_index(index: u64) -> Option<ErrorKind> {
        ErrorKind::ALL.get(usize::try_from(index).ok()?).copied()
    }
}

/// A JavaScript error raised by the runtime. It becomes an error object when it is thrown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsError {
    ReferenceError(String),
    TypeError(String),
    RangeError(String),
}

impl Display for JsError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind().name(), self.message())
    }
}

impl JsError {
    pub fn kind(&self) -> ErrorKind {
        match self {
            JsError::ReferenceError(_) => ErrorKind::ReferenceError,
            JsError::TypeError(_) => ErrorKind::TypeError,
            JsError::RangeError(_) => ErrorKind::RangeError,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            JsError::ReferenceError(message)
            | JsError::TypeError(message)
            | JsError::RangeError(message) => message,
        }
    }

    /// The error object that the error throws, as its constructor makes it.
    pub fn into_value(self) -> Value {
        new_error(self.kind(), JsString::new(self.message()))
    }
}

/// The constructors and their prototypes, indexed by [`ErrorKind`].
struct Builtins {
    prototypes: [&'static ObjectHeader; 4],
    constructors: [&'static Function; 4],
}

impl Builtins {
    /// `Error.prototype` inherits from `Object.prototype` and every other prototype from `Error.prototype`. Each has
    /// its `name` and an empty `message`; constructor and prototype point to each other. None of these properties is
    /// enumerable.
    fn new() -> Builtins {
        let error_prototype = Object::new().header();
        let prototypes = ErrorKind::ALL.map(|kind| match kind {
            ErrorKind::Error => error_prototype,
            _ => Object::with_prototype(Some(error_prototype)).header(),
        });
        let constructors = ErrorKind::ALL.map(|kind| {
            let code = match kind {
                ErrorKind::Error => construct::<0>,
                ErrorKind::TypeError => construct::<1>,
                ErrorKind::RangeError => construct::<2>,
                ErrorKind::ReferenceError => construct::<3>,
            };
            Function::native_constructor(code, kind.name(), 1)
        });
        for kind in ErrorKind::ALL {
            let prototype = prototypes[kind as usize];
            let constructor = constructors[kind as usize];
            prototype.define_hidden(key("name"), Value::from_string(JsString::new(kind.name())));
            prototype.define_hidden(key("message"), Value::from_string(JsString::new("")));
            prototype.define_hidden(key("constructor"), constructor.as_value());
            constructor
                .header()
                .define_hidden(key("prototype"), prototype.as_value());
        }
        Builtins {
            prototypes,
            constructors,
        }
    }
}

thread_local! {
    static BUILTINS: Builtins = Builtins::new();
}

fn key(text: &str) -> PropertyKey {
    PropertyKey::new(JsString::new(text))
}

fn prototype(kind: ErrorKind) -> &'static ObjectHeader {
    BUILTINS.with(|builtins| builtins.prototypes[kind as usize])
}

/// The constructor of the kind, a function value.
pub fn error_constructor(kind: ErrorKind) -> Value {
    BUILTINS.with(|builtins| builtins.constructors[kind as usize].as_value())
}

/// A new error object of the kind with an own `message`, which is not enumerable.
pub fn new_error(kind: ErrorKind, message: JsString) -> Value {
    let error = Object::error(prototype(kind)).header();
    error.define_hidden(key("message"), Value::from_string(message));
    error.as_value()
}

/// `Error(message)` and `new Error(message)` alike: a new error object, with an own `message` unless the message is
/// `undefined`.
///
/// # Safety
///
/// `arguments` points to `count` initialised values, or `count` is 0.
unsafe extern "C" fn construct<const KIND: u8>(
    _: Value,
    _: Value,
    arguments: *const Value,
    count: usize,
) -> Value {
    let kind = ErrorKind::ALL[usize::from(KIND)];
    let message = if count == 0 {
        Value::UNDEFINED
    } else {
        unsafe { *arguments }
    };
    if message.is_undefined() {
        Object::error(prototype(kind)).as_value()
    } else {
        new_error(kind, to_string(message))
    }
}

/// What an uncaught error shows: `name: message` for an error object, only `name` when the message is empty.
pub(crate) fn error_summary(error: &'static ObjectHeader) -> String {
    let value = error.as_value();
    let name = to_string(error.get(key("name"), value)).to_string_lossy();
    let message = to_string(error.get(key("message"), value)).to_string_lossy();
    if message.is_empty() {
        name
    } else {
        format!("{name}: {message}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::object_prototype;

    fn read(value: Value, name: &str) -> String {
        let object = value.as_object().expect("an object");
        to_string(object.get(key(name), value)).to_string_lossy()
    }

    #[test]
    fn errors_print_their_type_and_message() {
        assert_eq!(
            JsError::TypeError("Cannot read properties of undefined (reading 'x')".to_owned())
                .to_string(),
            "TypeError: Cannot read properties of undefined (reading 'x')"
        );
        assert_eq!(
            JsError::RangeError("Invalid string length".to_owned()).to_string(),
            "RangeError: Invalid string length"
        );
        assert_eq!(
            JsError::ReferenceError("x".to_owned()).to_string(),
            "ReferenceError: x"
        );
    }

    #[test]
    fn a_runtime_error_becomes_an_error_object_with_name_and_message() {
        let error = JsError::TypeError("x is not a function".to_owned()).into_value();
        let object = error.as_object().expect("an object");

        assert!(object.is_error());
        assert_eq!(read(error, "name"), "TypeError");
        assert_eq!(read(error, "message"), "x is not a function");
        assert!(object.own_properties().is_empty());
        assert_eq!(error_summary(object), "TypeError: x is not a function");
    }

    #[test]
    fn every_error_prototype_inherits_from_error_prototype() {
        let error_prototype = prototype(ErrorKind::Error);

        assert!(std::ptr::eq(
            error_prototype.prototype().expect("a prototype"),
            object_prototype()
        ));
        for kind in [
            ErrorKind::TypeError,
            ErrorKind::RangeError,
            ErrorKind::ReferenceError,
        ] {
            assert!(std::ptr::eq(
                prototype(kind).prototype().expect("a prototype"),
                error_prototype
            ));
            assert_eq!(read(prototype(kind).as_value(), "name"), kind.name());
            assert_eq!(read(prototype(kind).as_value(), "message"), "");
        }
    }

    #[test]
    fn a_constructor_makes_an_error_with_or_without_a_message() {
        let constructor = error_constructor(ErrorKind::RangeError)
            .as_function()
            .expect("a function");
        let arguments = [Value::from_i32(7)];

        let with_message = unsafe { constructor.call(arguments.as_ptr(), 1) };
        let without_message = unsafe { constructor.call(std::ptr::null(), 0) };

        assert_eq!(read(with_message, "message"), "7");
        assert_eq!(read(with_message, "name"), "RangeError");
        assert_eq!(read(without_message, "message"), "");
        assert_eq!(
            error_summary(without_message.as_object().expect("an object")),
            "RangeError"
        );
        assert!(constructor.name().eq_ascii("RangeError"));
        assert_eq!(constructor.length(), 1);
        assert_eq!(
            read(error_constructor(ErrorKind::RangeError), "prototype"),
            "[object Object]"
        );
    }

    #[test]
    fn kinds_are_numbered_in_order() {
        for (index, kind) in ErrorKind::ALL.into_iter().enumerate() {
            assert_eq!(ErrorKind::from_index(index as u64), Some(kind));
        }
        assert_eq!(ErrorKind::from_index(4), None);
    }
}
