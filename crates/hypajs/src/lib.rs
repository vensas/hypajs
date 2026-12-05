use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use hypajs_parser::Diagnostic;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
Usage: hypajs [OPTIONS] [COMMAND]

Commands:
  check <FILE>     Parse a JavaScript file and report errors
  dump-hir <FILE>  Print the HIR of a JavaScript file

Options:
  -h, --help     Print help
  -V, --version  Print version
";

const EXIT_USAGE: u8 = 2;

pub fn run<I>(args: I, stdout: &mut dyn Write, stderr: &mut dyn Write) -> io::Result<ExitCode>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    let Some(first) = args.next() else {
        stderr.write_all(USAGE.as_bytes())?;
        return Ok(ExitCode::from(EXIT_USAGE));
    };
    if let Some(command @ ("check" | "dump-hir")) = first.to_str() {
        let file = match (args.next(), args.next()) {
            (Some(file), None) => file,
            (Some(_), Some(extra)) => return usage_error(&extra, stderr),
            (None, _) => {
                write!(stderr, "error: '{command}' requires a file\n\n{USAGE}")?;
                return Ok(ExitCode::from(EXIT_USAGE));
            }
        };
        let file = Path::new(&file);
        return if command == "check" {
            check(file, stderr)
        } else {
            dump_hir(file, stdout, stderr)
        };
    }
    if let Some(extra) = args.next() {
        return usage_error(&extra, stderr);
    }
    match first.to_str() {
        Some("-V" | "--version") => writeln!(stdout, "hypajs {VERSION}")?,
        Some("-h" | "--help") => stdout.write_all(USAGE.as_bytes())?,
        _ => return usage_error(&first, stderr),
    }
    Ok(ExitCode::SUCCESS)
}

fn check(file: &Path, stderr: &mut dyn Write) -> io::Result<ExitCode> {
    let Some(source) = read_source(file, stderr)? else {
        return Ok(ExitCode::FAILURE);
    };
    let diagnostics = hypajs_parser::check(&source);
    report(file, &diagnostics, stderr)?;
    Ok(if diagnostics.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn dump_hir(file: &Path, stdout: &mut dyn Write, stderr: &mut dyn Write) -> io::Result<ExitCode> {
    let Some(source) = read_source(file, stderr)? else {
        return Ok(ExitCode::FAILURE);
    };
    match hypajs_hir::lower(&source) {
        Ok(program) => {
            write!(stdout, "{program}")?;
            Ok(ExitCode::SUCCESS)
        }
        Err(diagnostics) => {
            report(file, &diagnostics, stderr)?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn read_source(file: &Path, stderr: &mut dyn Write) -> io::Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(source) => Ok(Some(source)),
        Err(error) => {
            writeln!(stderr, "error: cannot read '{}': {error}", file.display())?;
            Ok(None)
        }
    }
}

fn report(file: &Path, diagnostics: &[Diagnostic], stderr: &mut dyn Write) -> io::Result<()> {
    let name = file.display();
    for diagnostic in diagnostics {
        let message = &diagnostic.message;
        match diagnostic.position {
            Some(position) => writeln!(
                stderr,
                "{name}:{}:{}: error: {message}",
                position.line, position.column
            )?,
            None => writeln!(stderr, "{name}: error: {message}")?,
        }
    }
    Ok(())
}

fn usage_error(argument: &OsStr, stderr: &mut dyn Write) -> io::Result<ExitCode> {
    let argument = argument.to_string_lossy();
    write!(stderr, "error: unexpected argument '{argument}'\n\n{USAGE}")?;
    Ok(ExitCode::from(EXIT_USAGE))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Outcome {
        code: ExitCode,
        stdout: String,
        stderr: String,
    }

    fn run_with(args: &[&str]) -> Outcome {
        run_with_os(args.iter().map(OsString::from).collect())
    }

    fn run_with_os(args: Vec<OsString>) -> Outcome {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run(args, &mut stdout, &mut stderr).expect("writing to a Vec cannot fail");
        Outcome {
            code,
            stdout: String::from_utf8(stdout).expect("stdout is UTF-8"),
            stderr: String::from_utf8(stderr).expect("stderr is UTF-8"),
        }
    }

    #[test]
    fn long_version_flag_prints_name_and_version() {
        let outcome = run_with(&["--version"]);

        assert_eq!(outcome.code, ExitCode::SUCCESS);
        assert_eq!(outcome.stdout, format!("hypajs {VERSION}\n"));
        assert_eq!(outcome.stderr, "");
    }

    #[test]
    fn short_version_flag_matches_long_flag() {
        assert_eq!(run_with(&["-V"]).stdout, run_with(&["--version"]).stdout);
    }

    #[test]
    fn help_flag_prints_usage_to_stdout() {
        for flag in ["--help", "-h"] {
            let outcome = run_with(&[flag]);

            assert_eq!(outcome.code, ExitCode::SUCCESS);
            assert_eq!(outcome.stdout, USAGE);
            assert_eq!(outcome.stderr, "");
        }
    }

    #[test]
    fn help_lists_the_check_command() {
        let outcome = run_with(&["--help"]);

        assert!(
            outcome.stdout.contains("  check <FILE>  "),
            "{}",
            outcome.stdout
        );
    }

    fn fixture(name: &str) -> String {
        format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn check_of_a_valid_file_succeeds_without_output() {
        let outcome = run_with(&["check", &fixture("valid.js")]);

        assert_eq!(outcome.code, ExitCode::SUCCESS);
        assert_eq!(outcome.stdout, "");
        assert_eq!(outcome.stderr, "");
    }

    #[test]
    fn check_prints_file_line_column_and_message_for_each_diagnostic() {
        let file = fixture("syntax-error.js");
        let outcome = run_with(&["check", &file]);

        assert_eq!(outcome.code, ExitCode::FAILURE);
        assert_eq!(outcome.stdout, "");
        assert_eq!(
            outcome.stderr,
            format!("{file}:2:11: error: Unexpected token\n")
        );
    }

    #[test]
    fn check_without_a_file_is_a_usage_error() {
        let outcome = run_with(&["check"]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert_eq!(
            outcome.stderr,
            format!("error: 'check' requires a file\n\n{USAGE}")
        );
    }

    #[test]
    fn check_with_two_files_is_a_usage_error() {
        let outcome = run_with(&["check", &fixture("valid.js"), "second.js"]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with("error: unexpected argument 'second.js'\n")
        );
    }

    #[test]
    fn unreadable_file_exits_one_and_names_the_file() {
        let file = fixture("does-not-exist.js");
        let outcome = run_with(&["check", &file]);

        assert_eq!(outcome.code, ExitCode::FAILURE);
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with(&format!("error: cannot read '{file}': ")),
            "{}",
            outcome.stderr
        );
    }

    #[test]
    fn file_that_is_not_utf8_is_reported_as_unreadable() {
        let file = fixture("not-utf8.js");
        let outcome = run_with(&["check", &file]);

        assert_eq!(outcome.code, ExitCode::FAILURE);
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with(&format!("error: cannot read '{file}': ")),
            "{}",
            outcome.stderr
        );
    }

    #[test]
    fn help_lists_the_dump_hir_command() {
        let outcome = run_with(&["--help"]);

        assert!(
            outcome.stdout.contains("  dump-hir <FILE>  "),
            "{}",
            outcome.stdout
        );
    }

    #[test]
    fn dump_hir_prints_the_hir_of_a_valid_file() {
        let outcome = run_with(&["dump-hir", &fixture("valid-hir.js")]);

        assert_eq!(outcome.code, ExitCode::SUCCESS);
        assert_eq!(
            outcome.stdout,
            "slots\n  $0 let a\nbody\n  init $0:a 1\n  expr (console.log (add (load $0:a) 2))\n"
        );
        assert_eq!(outcome.stderr, "");
    }

    #[test]
    fn dump_hir_reports_lowering_errors_like_check() {
        let file = fixture("const-assignment.js");
        let outcome = run_with(&["dump-hir", &file]);

        assert_eq!(outcome.code, ExitCode::FAILURE);
        assert_eq!(outcome.stdout, "");
        assert_eq!(
            outcome.stderr,
            format!("{file}:2:1: error: cannot assign to `limit` because it is a constant\n")
        );
    }

    #[test]
    fn dump_hir_reports_syntax_errors() {
        let file = fixture("syntax-error.js");
        let outcome = run_with(&["dump-hir", &file]);

        assert_eq!(outcome.code, ExitCode::FAILURE);
        assert_eq!(outcome.stdout, "");
        assert_eq!(
            outcome.stderr,
            format!("{file}:2:11: error: Unexpected token\n")
        );
    }

    #[test]
    fn dump_hir_without_a_file_is_a_usage_error() {
        let outcome = run_with(&["dump-hir"]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert_eq!(
            outcome.stderr,
            format!("error: 'dump-hir' requires a file\n\n{USAGE}")
        );
    }

    #[test]
    fn dump_hir_with_two_files_is_a_usage_error() {
        let outcome = run_with(&["dump-hir", &fixture("valid-hir.js"), "second.js"]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with("error: unexpected argument 'second.js'\n")
        );
    }

    #[test]
    fn dump_hir_of_an_unreadable_file_exits_one_and_names_the_file() {
        let file = fixture("does-not-exist.js");
        let outcome = run_with(&["dump-hir", &file]);

        assert_eq!(outcome.code, ExitCode::FAILURE);
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with(&format!("error: cannot read '{file}': ")),
            "{}",
            outcome.stderr
        );
    }

    #[test]
    fn no_arguments_is_a_usage_error() {
        let outcome = run_with(&[]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert_eq!(outcome.stderr, USAGE);
    }

    #[test]
    fn unknown_argument_is_named_in_the_error() {
        let outcome = run_with(&["--nope"]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert_eq!(
            outcome.stderr,
            format!("error: unexpected argument '--nope'\n\n{USAGE}")
        );
    }

    #[test]
    fn arguments_after_the_first_are_rejected() {
        let outcome = run_with(&["--version", "extra"]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with("error: unexpected argument 'extra'\n")
        );
    }

    #[cfg(unix)]
    #[test]
    fn argument_that_is_not_utf8_is_a_usage_error() {
        use std::os::unix::ffi::OsStringExt;

        let outcome = run_with_os(vec![OsString::from_vec(vec![0xff])]);

        assert_eq!(outcome.code, ExitCode::from(EXIT_USAGE));
        assert_eq!(outcome.stdout, "");
        assert!(
            outcome
                .stderr
                .starts_with("error: unexpected argument '\u{fffd}'\n")
        );
    }
}
