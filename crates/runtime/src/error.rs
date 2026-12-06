use std::fmt::{self, Display, Formatter};
use std::io::{self, Write};

/// A JavaScript error thrown by the runtime. Exceptions cannot be caught yet, so `throw` ends the process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsError {
    ReferenceError(String),
    TypeError(String),
    RangeError(String),
}

impl Display for JsError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            JsError::ReferenceError(message) => write!(f, "ReferenceError: {message}"),
            JsError::TypeError(message) => write!(f, "TypeError: {message}"),
            JsError::RangeError(message) => write!(f, "RangeError: {message}"),
        }
    }
}

impl JsError {
    /// Prints the error as uncaught on stderr and exits with status 1, as Node does.
    pub fn throw(&self) -> ! {
        let _ = io::stdout().flush();
        let _ = writeln!(io::stderr(), "Uncaught {self}");
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
