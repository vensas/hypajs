//! Runs one test262 test: composes its source with the harness, builds it with hypajs, runs the binary and judges
//! the result as test262's INTERPRETING.md describes.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::metadata::{Metadata, Negative};

/// Flags whose tests need a host feature the runner does not provide.
const UNSUPPORTED_FLAGS: &[&str] = &["async", "module", "CanBlockIsFalse", "CanBlockIsTrue"];

const BUILD_TIMEOUT: Duration = Duration::from_secs(60);
const RUN_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Sloppy,
    Strict,
    Raw,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Sloppy => "sloppy",
            Mode::Strict => "strict",
            Mode::Raw => "raw",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail(String),
    Skip(String),
}

/// The reason to skip a test, or `None` when it runs: a flag the runner can't honour, or a feature that is not in
/// `features`, the features in scope.
pub fn skip_reason(metadata: &Metadata, features: &BTreeSet<String>) -> Option<String> {
    if let Some(flag) = metadata
        .flags
        .iter()
        .find(|flag| UNSUPPORTED_FLAGS.contains(&flag.as_str()))
    {
        return Some(format!("flag {flag}"));
    }
    metadata
        .features
        .iter()
        .find(|feature| !features.contains(*feature))
        .map(|feature| format!("feature {feature}"))
}

/// The modes a test runs in. A test without `onlyStrict`, `noStrict` or `raw` runs in both strict and sloppy mode.
pub fn modes(metadata: &Metadata) -> Vec<Mode> {
    if metadata.has_flag("raw") {
        vec![Mode::Raw]
    } else if metadata.has_flag("onlyStrict") {
        vec![Mode::Strict]
    } else if metadata.has_flag("noStrict") {
        vec![Mode::Sloppy]
    } else {
        vec![Mode::Sloppy, Mode::Strict]
    }
}

/// The program for one mode: `"use strict";` in strict mode, then `assert.js`, `sta.js` and the test's includes
/// (except in raw mode), then the test.
pub fn compose(
    metadata: &Metadata,
    mode: Mode,
    test: &str,
    harness: &dyn Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut program = String::new();
    if mode == Mode::Strict {
        program.push_str("\"use strict\";\n");
    }
    if mode != Mode::Raw {
        let mut included = Vec::new();
        for name in ["assert.js", "sta.js"]
            .into_iter()
            .chain(metadata.includes.iter().map(String::as_str))
        {
            if included.contains(&name) {
                continue;
            }
            included.push(name);
            program.push_str(&harness(name)?);
            program.push('\n');
        }
    }
    program.push_str(test);
    Ok(program)
}

#[derive(Debug)]
pub struct Build {
    pub success: bool,
    pub stderr: String,
}

#[derive(Debug)]
pub struct Run {
    pub code: Option<i32>,
    pub timed_out: bool,
    pub stderr: String,
}

/// Whether a negative test is decided by the build alone.
pub fn is_early(negative: Option<&Negative>) -> bool {
    negative.is_some_and(|negative| negative.phase == "parse" || negative.phase == "resolution")
}

/// Judges a test from its build and, unless `is_early`, its run.
pub fn judge(negative: Option<&Negative>, build: &Build, run: Option<&Run>) -> Result<(), String> {
    if let Some(negative) = negative.filter(|negative| is_early(Some(negative))) {
        if build.success {
            return Err(format!(
                "expected a {} in phase {}, but the build succeeded",
                negative.error, negative.phase
            ));
        }
        let diagnostics: Vec<&str> = build
            .stderr
            .lines()
            .filter(|line| line.contains(": error: "))
            .collect();
        if let Some(unsupported) = diagnostics
            .iter()
            .find(|line| line.contains("not supported"))
        {
            return Err(message(unsupported));
        }
        if diagnostics.is_empty() {
            return Err(format!(
                "the build failed without a diagnostic: {}",
                first_line(&build.stderr)
            ));
        }
        return Ok(());
    }
    if !build.success {
        return Err(format!(
            "build failed: {}",
            message(&first_line(&build.stderr))
        ));
    }
    let run = run.ok_or("the test did not run")?;
    if run.timed_out {
        return Err(format!("timed out after {} s", RUN_TIMEOUT.as_secs()));
    }
    match negative {
        Some(negative) => {
            let expected = format!("Uncaught {}", negative.error);
            let thrown = run.stderr.lines().next().unwrap_or_default();
            let matches = thrown
                .strip_prefix(&expected)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with([':', ' ']));
            if run.code == Some(1) && matches {
                Ok(())
            } else {
                Err(format!(
                    "expected {expected}, got {}: {}",
                    describe(run.code),
                    first_line(&run.stderr)
                ))
            }
        }
        None if run.code == Some(0) => Ok(()),
        None => Err(format!(
            "{}: {}",
            describe(run.code),
            first_line(&run.stderr)
        )),
    }
}

fn describe(code: Option<i32>) -> String {
    code.map_or_else(
        || "killed by a signal".to_owned(),
        |code| format!("exit {code}"),
    )
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("(no output)").to_owned()
}

/// A diagnostic without its `file:line:column: error: ` prefix.
fn message(line: &str) -> String {
    line.split_once(": error: ")
        .map_or(line, |(_, message)| message)
        .to_owned()
}

/// Runs tests in a working directory of its own and builds programs by running `compiler` with
/// `<source> <output>`.
pub struct Runner {
    pub compiler: Vec<std::ffi::OsString>,
    pub work: PathBuf,
}

impl Runner {
    pub fn run(
        &self,
        metadata: &Metadata,
        test: &str,
        harness: &dyn Fn(&str) -> Result<String, String>,
    ) -> Outcome {
        for mode in modes(metadata) {
            if let Err(reason) = self.run_mode(metadata, mode, test, harness) {
                return Outcome::Fail(format!("{}: {reason}", mode.name()));
            }
        }
        Outcome::Pass
    }

    fn run_mode(
        &self,
        metadata: &Metadata,
        mode: Mode,
        test: &str,
        harness: &dyn Fn(&str) -> Result<String, String>,
    ) -> Result<(), String> {
        let program = compose(metadata, mode, test, harness)?;
        let source = self.work.join("test.js");
        let binary = self.work.join("test");
        let log = self.work.join("stderr");
        let _ = fs::remove_file(&binary);
        fs::write(&source, program)
            .map_err(|error| format!("cannot write the program: {error}"))?;

        let negative = metadata.negative.as_ref();
        let (compiler, arguments) = self
            .compiler
            .split_first()
            .ok_or("no compiler is configured")?;
        let mut command = Command::new(compiler);
        command.args(arguments).arg(&source).arg(&binary);
        let (code, timed_out, stderr) = execute(command, &log, BUILD_TIMEOUT)?;
        let build = Build {
            success: code == Some(0) && !timed_out,
            stderr,
        };
        if is_early(negative) || !build.success {
            return judge(negative, &build, None);
        }

        let (code, timed_out, stderr) = execute(Command::new(&binary), &log, RUN_TIMEOUT)?;
        judge(
            negative,
            &build,
            Some(&Run {
                code,
                timed_out,
                stderr,
            }),
        )
    }
}

/// Runs `command` with stdout discarded and stderr in `log`, and kills it after `timeout`.
fn execute(
    mut command: Command,
    log: &Path,
    timeout: Duration,
) -> Result<(Option<i32>, bool, String), String> {
    let file =
        File::create(log).map_err(|error| format!("cannot create '{}': {error}", log.display()))?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(file)
        .spawn()
        .map_err(|error| format!("cannot start {:?}: {error}", command.get_program()))?;
    let deadline = Instant::now() + timeout;
    let mut pause = Duration::from_millis(1);
    let (code, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (status.code(), false),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break (None, true);
            }
            Ok(None) => {
                thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(20));
            }
            Err(error) => return Err(format!("cannot wait for the process: {error}")),
        }
    };
    let stderr =
        fs::read(log).map_err(|error| format!("cannot read '{}': {error}", log.display()))?;
    Ok((
        code,
        timed_out,
        String::from_utf8_lossy(&stderr).into_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(flags: &[&str], features: &[&str]) -> Metadata {
        Metadata {
            flags: flags.iter().map(|flag| (*flag).to_owned()).collect(),
            features: features
                .iter()
                .map(|feature| (*feature).to_owned())
                .collect(),
            ..Metadata::default()
        }
    }

    fn negative(phase: &str, error: &str) -> Negative {
        Negative {
            phase: phase.to_owned(),
            error: error.to_owned(),
        }
    }

    fn built() -> Build {
        Build {
            success: true,
            stderr: String::new(),
        }
    }

    fn ran(code: i32, stderr: &str) -> Run {
        Run {
            code: Some(code),
            timed_out: false,
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn tests_with_unsupported_flags_or_features_are_skipped() {
        let features: BTreeSet<String> = ["let".to_owned()].into();

        assert_eq!(
            skip_reason(&metadata(&["async"], &[]), &features).as_deref(),
            Some("flag async")
        );
        assert_eq!(
            skip_reason(&metadata(&["module"], &[]), &features).as_deref(),
            Some("flag module")
        );
        assert_eq!(
            skip_reason(&metadata(&[], &["let", "class"]), &features).as_deref(),
            Some("feature class")
        );
        assert_eq!(
            skip_reason(&metadata(&["onlyStrict"], &["let"]), &features),
            None
        );
    }

    #[test]
    fn modes_follow_the_strictness_flags() {
        assert_eq!(modes(&metadata(&[], &[])), [Mode::Sloppy, Mode::Strict]);
        assert_eq!(modes(&metadata(&["onlyStrict"], &[])), [Mode::Strict]);
        assert_eq!(modes(&metadata(&["noStrict"], &[])), [Mode::Sloppy]);
        assert_eq!(modes(&metadata(&["raw"], &[])), [Mode::Raw]);
    }

    #[test]
    fn the_program_starts_with_the_directive_and_the_harness() {
        let mut test = metadata(&[], &[]);
        test.includes = vec!["compareArray.js".to_owned(), "assert.js".to_owned()];
        let harness = |name: &str| Ok(format!("// {name}"));

        assert_eq!(
            compose(&test, Mode::Strict, "body;", &harness).unwrap(),
            "\"use strict\";\n// assert.js\n// sta.js\n// compareArray.js\nbody;"
        );
        assert_eq!(
            compose(&test, Mode::Sloppy, "body;", &harness).unwrap(),
            "// assert.js\n// sta.js\n// compareArray.js\nbody;"
        );
        assert_eq!(
            compose(&test, Mode::Raw, "body;", &harness).unwrap(),
            "body;"
        );
    }

    #[test]
    fn a_missing_harness_file_is_an_error() {
        let harness = |name: &str| Err(format!("no {name}"));

        assert_eq!(
            compose(&metadata(&[], &[]), Mode::Sloppy, "", &harness),
            Err("no assert.js".to_owned())
        );
    }

    #[test]
    fn a_positive_test_passes_when_it_exits_0() {
        assert_eq!(judge(None, &built(), Some(&ran(0, ""))), Ok(()));
        assert_eq!(
            judge(None, &built(), Some(&ran(1, "Uncaught Test262Error {}\n"))),
            Err("exit 1: Uncaught Test262Error {}".to_owned())
        );
    }

    #[test]
    fn a_failed_build_fails_a_positive_test() {
        let build = Build {
            success: false,
            stderr: "t.js:1:1: error: a `switch` statement is not supported yet\n".to_owned(),
        };

        assert_eq!(
            judge(None, &build, None),
            Err("build failed: a `switch` statement is not supported yet".to_owned())
        );
    }

    #[test]
    fn a_timeout_fails_the_test() {
        let run = Run {
            code: None,
            timed_out: true,
            stderr: String::new(),
        };

        assert!(judge(None, &built(), Some(&run)).is_err());
    }

    #[test]
    fn an_early_error_test_passes_when_the_build_reports_a_diagnostic() {
        let expected = negative("parse", "SyntaxError");
        let rejected = Build {
            success: false,
            stderr: "t.js:3:5: error: Unexpected token\n".to_owned(),
        };
        let unsupported = Build {
            success: false,
            stderr: "t.js:3:5: error: `with` is not supported\n".to_owned(),
        };
        let link_failure = Build {
            success: false,
            stderr: "error: cannot find clang\n".to_owned(),
        };

        assert_eq!(judge(Some(&expected), &rejected, None), Ok(()));
        assert_eq!(
            judge(Some(&expected), &unsupported, None),
            Err("`with` is not supported".to_owned())
        );
        assert!(judge(Some(&expected), &link_failure, None).is_err());
        assert!(judge(Some(&expected), &built(), None).is_err());
    }

    #[test]
    fn a_runtime_error_test_passes_when_the_error_is_uncaught() {
        let expected = negative("runtime", "TypeError");

        assert_eq!(
            judge(
                Some(&expected),
                &built(),
                Some(&ran(1, "Uncaught TypeError: x is not a function\n"))
            ),
            Ok(())
        );
        assert!(
            judge(
                Some(&expected),
                &built(),
                Some(&ran(1, "Uncaught TypeErrorX\n"))
            )
            .is_err()
        );
        assert!(judge(Some(&expected), &built(), Some(&ran(0, ""))).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_process_past_its_timeout_is_killed() {
        let log =
            std::env::temp_dir().join(format!("hypajs-test262-timeout-{}", std::process::id()));
        let mut sleeping = Command::new("sleep");
        sleeping.arg("5");
        let started = Instant::now();

        let (code, timed_out, _) = execute(sleeping, &log, Duration::from_millis(100)).unwrap();

        assert!(timed_out);
        assert_eq!(code, None);
        assert!(started.elapsed() < Duration::from_secs(4));
        let (code, timed_out, _) =
            execute(Command::new("true"), &log, Duration::from_secs(5)).unwrap();
        assert!(!timed_out);
        assert_eq!(code, Some(0));
        fs::remove_file(&log).unwrap();
    }
}
