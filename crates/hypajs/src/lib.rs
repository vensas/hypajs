use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::process::ExitCode;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
Usage: hypajs [OPTIONS]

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
