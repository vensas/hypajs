mod position;
mod unsupported;

use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use oxc_parser::Parser;
use oxc_span::SourceType;

use position::LineIndex;
pub use position::Position;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub position: Option<Position>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceError {
    pub offset: u32,
    pub message: String,
}

struct Finding {
    offset: Option<u32>,
    message: String,
}

impl From<SourceError> for Finding {
    fn from(error: SourceError) -> Self {
        Self {
            offset: Some(error.offset),
            message: error.message,
        }
    }
}

pub fn check(source: &str) -> Vec<Diagnostic> {
    parse(source, |_| Ok(())).err().unwrap_or_default()
}

/// Parses `source` and rejects syntax errors and unsupported constructs. Only a program without them reaches
/// `lower`, whose errors are reported in the same form.
pub fn parse<T>(
    source: &str,
    lower: impl FnOnce(&Program<'_>) -> Result<T, Vec<SourceError>>,
) -> Result<T, Vec<Diagnostic>> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::unambiguous()).parse();

    let mut findings: Vec<Finding> = parsed
        .diagnostics
        .errors()
        .map(|error| Finding {
            offset: error.labels.first().map(|label| label.offset()),
            message: error.message.to_string(),
        })
        .collect();
    if findings.is_empty() {
        findings = if parsed.fatal_error {
            vec![Finding {
                offset: None,
                message: "the source could not be parsed".to_owned(),
            }]
        } else {
            unsupported::find(&parsed.program)
        };
    }
    if findings.is_empty() {
        match lower(&parsed.program) {
            Ok(lowered) => return Ok(lowered),
            Err(errors) => findings = errors.into_iter().map(Finding::from).collect(),
        }
    }
    Err(to_diagnostics(source, findings))
}

fn to_diagnostics(source: &str, mut findings: Vec<Finding>) -> Vec<Diagnostic> {
    findings.sort_by_key(|finding| finding.offset);
    let lines = LineIndex::new(source);
    findings
        .into_iter()
        .map(|finding| Diagnostic {
            message: finding.message,
            position: finding.offset.map(|offset| lines.position(offset as usize)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(source: &str) -> Vec<(usize, usize)> {
        check(source)
            .iter()
            .map(|diagnostic| {
                let position = diagnostic.position.expect("diagnostic has a position");
                (position.line, position.column)
            })
            .collect()
    }

    fn only_diagnostic(source: &str) -> (usize, usize, String) {
        let diagnostics = check(source);
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        let position = diagnostics[0].position.expect("diagnostic has a position");
        (
            position.line,
            position.column,
            diagnostics[0].message.clone(),
        )
    }

    #[test]
    fn parse_passes_a_valid_program_to_the_lowering() {
        let statements = parse("let a = 1;\na;\n", |program| Ok(program.body.len()));

        assert_eq!(statements, Ok(2));
    }

    #[test]
    fn parse_does_not_lower_a_program_with_errors() {
        let mut lowered = false;
        let result = parse("eval('1');", |_| {
            lowered = true;
            Ok(())
        });

        let diagnostics = result.expect_err("eval is rejected");
        assert!(!lowered);
        assert!(diagnostics[0].message.contains("`eval`"));
    }

    #[test]
    fn parse_reports_lowering_errors_sorted_with_positions() {
        let result = parse("a;\n  b;\n", |_| -> Result<(), _> {
            Err(vec![
                SourceError {
                    offset: 5,
                    message: "second".to_owned(),
                },
                SourceError {
                    offset: 0,
                    message: "first".to_owned(),
                },
            ])
        });

        let diagnostics = result.expect_err("lowering failed");
        let summary: Vec<(usize, usize, &str)> = diagnostics
            .iter()
            .map(|diagnostic| {
                let position = diagnostic.position.expect("diagnostic has a position");
                (position.line, position.column, diagnostic.message.as_str())
            })
            .collect();
        assert_eq!(summary, [(1, 1, "first"), (2, 3, "second")]);
    }

    #[test]
    fn valid_source_has_no_diagnostics() {
        let source = "\
function add(a, b) { return a + b; }
const total = add(1, 2);
if (total > 2) { throw new Error('too big'); }
";
        assert_eq!(check(source), []);
    }

    #[test]
    fn empty_source_has_no_diagnostics() {
        assert_eq!(check(""), []);
    }

    #[test]
    fn module_syntax_is_valid() {
        assert_eq!(check("import a from './a.js';\nexport const b = a;\n"), []);
    }

    #[test]
    fn syntax_error_is_reported_at_its_line_and_column() {
        let (line, column, message) = only_diagnostic("let a = 1;\nlet b = ;\n");

        assert_eq!((line, column), (2, 9));
        assert_eq!(message, "Unexpected token");
    }

    #[test]
    fn syntax_error_at_the_end_of_input_has_a_position() {
        let (line, column, _) = only_diagnostic("let a = (");

        assert_eq!((line, column), (1, 10));
    }

    #[test]
    fn syntax_error_after_non_ascii_text_counts_characters() {
        let (line, column, _) = only_diagnostic("'äö€'; let b = ;");

        assert_eq!((line, column), (1, 16));
    }

    #[test]
    fn syntax_errors_hide_unsupported_constructs() {
        let diagnostics = check("eval('1');\nlet b = ;\n");

        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(diagnostics[0].message, "Unexpected token");
    }

    #[test]
    fn direct_eval_call_is_rejected() {
        let (line, column, message) = only_diagnostic("let a = 1;\n  eval('a + 1');\n");

        assert_eq!((line, column), (2, 3));
        assert!(message.contains("`eval`"), "{message}");
    }

    #[test]
    fn parenthesized_eval_call_is_a_direct_eval() {
        let (line, column, message) = only_diagnostic("(eval)('1');");

        assert_eq!((line, column), (1, 1));
        assert!(message.contains("`eval`"), "{message}");
    }

    #[test]
    fn eval_inside_nested_code_is_rejected() {
        let source = "function f() {\n  return [1].map((x) => eval('x'));\n}\n";

        assert_eq!(positions(source), [(2, 25)]);
    }

    #[test]
    fn eval_in_the_argument_of_eval_is_reported_too() {
        assert_eq!(positions("eval(eval('1'));"), [(1, 1), (1, 6)]);
    }

    #[test]
    fn other_uses_of_the_name_eval_are_not_direct_eval_calls() {
        for source in [
            "obj.eval('1');",
            "eval?.('1');",
            "const e = eval;",
            "evaluate('1');",
            "'eval(1)';",
        ] {
            assert_eq!(check(source), [], "{source}");
        }
    }

    #[test]
    fn new_function_is_rejected() {
        let (line, column, message) =
            only_diagnostic("const add =\n    new Function('a', 'b', 'return a + b');\n");

        assert_eq!((line, column), (2, 5));
        assert!(message.contains("`new Function`"), "{message}");
    }

    #[test]
    fn new_function_without_arguments_is_rejected() {
        assert_eq!(positions("const f = new Function;"), [(1, 11)]);
        assert_eq!(positions("const f = new (Function)();"), [(1, 11)]);
    }

    #[test]
    fn other_uses_of_the_name_function_are_not_new_function() {
        for source in [
            "new Foo();",
            "new ns.Function();",
            "Function.prototype.call;",
            "const f = function () {};",
            "x instanceof Function;",
        ] {
            assert_eq!(check(source), [], "{source}");
        }
    }

    #[test]
    fn with_statement_is_rejected() {
        let (line, column, message) = only_diagnostic("const o = {};\nwith (o) { a; }\n");

        assert_eq!((line, column), (2, 1));
        assert!(message.contains("`with`"), "{message}");
    }

    #[test]
    fn with_statement_in_strict_code_gets_the_same_diagnostic() {
        let (line, column, message) = only_diagnostic("'use strict';\nwith (o) {}\n");

        assert_eq!((line, column), (2, 1));
        assert!(message.contains("`with`"), "{message}");
    }

    #[test]
    fn nested_with_statements_are_each_reported() {
        assert_eq!(positions("with (a) { with (b) {} }"), [(1, 1), (1, 12)]);
    }

    #[test]
    fn every_unsupported_construct_is_reported_in_source_order() {
        let source = "\
with (o) {
  eval('1');
}
const f = new Function('return 1');
";
        let diagnostics = check(source);
        let summary: Vec<(usize, usize, bool)> = diagnostics
            .iter()
            .zip(["`with`", "`eval`", "`new Function`"])
            .map(|(diagnostic, construct)| {
                let position = diagnostic.position.expect("diagnostic has a position");
                (
                    position.line,
                    position.column,
                    diagnostic.message.contains(construct),
                )
            })
            .collect();

        assert_eq!(diagnostics.len(), 3, "{diagnostics:?}");
        assert_eq!(summary, [(1, 1, true), (2, 3, true), (4, 11, true)]);
    }
}
