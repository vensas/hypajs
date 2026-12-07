//! Exceptions use an error flag instead of unwind tables. A runtime function or a compiled function that throws
//! stores the thrown value as the pending exception and returns [`Value::EXCEPTION`]; its caller checks the result
//! and either catches the pending exception or returns [`Value::EXCEPTION`] itself.

use std::cell::Cell;
use std::io::{self, Write};

use crate::error::{JsError, error_summary};
use crate::print::inspect;
use crate::value::Value;

thread_local! {
    static PENDING: Cell<Option<Value>> = const { Cell::new(None) };
}

/// Makes `value` the pending exception; returns [`Value::EXCEPTION`] for the caller to return.
pub fn raise(value: Value) -> Value {
    PENDING.set(Some(value));
    Value::EXCEPTION
}

/// Throws the error object of `error`.
pub fn raise_error(error: JsError) -> Value {
    raise(error.into_value())
}

/// Takes the pending exception, which a `catch` or `finally` receives; `None` when nothing was thrown.
pub fn take_exception() -> Option<Value> {
    PENDING.take()
}

/// What `Uncaught` is followed by: `name: message` for an error object, and what `util.inspect` shows for any other
/// value.
pub fn uncaught_text(value: Value) -> String {
    match value.as_object() {
        Some(object) if object.is_error() => error_summary(object),
        _ => inspect(value),
    }
}

/// Prints the exception as uncaught on stderr and exits with status 1, as Node does.
pub fn report_uncaught(value: Value) -> ! {
    let _ = io::stdout().flush();
    let _ = writeln!(io::stderr(), "Uncaught {}", uncaught_text(value));
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::string::JsString;

    #[test]
    fn a_raised_value_is_pending_until_it_is_taken() {
        assert_eq!(raise(Value::from_i32(1)), Value::EXCEPTION);
        assert_eq!(take_exception(), Some(Value::from_i32(1)));
        assert_eq!(take_exception(), None);
    }

    #[test]
    fn a_raised_error_is_pending_as_an_error_object() {
        assert_eq!(
            raise_error(JsError::RangeError("Invalid array length".to_owned())),
            Value::EXCEPTION
        );
        let error = take_exception().expect("an exception is pending");

        assert_eq!(uncaught_text(error), "RangeError: Invalid array length");
    }

    #[test]
    fn other_values_show_as_util_inspect_shows_them() {
        assert_eq!(uncaught_text(Value::from_i32(1)), "1");
        assert_eq!(
            uncaught_text(Value::from_string(JsString::new("boom"))),
            "'boom'"
        );
        assert_eq!(uncaught_text(Value::UNDEFINED), "undefined");
    }
}
