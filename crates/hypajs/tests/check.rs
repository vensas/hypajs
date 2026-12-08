use std::process::{Command, Output};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn check(file: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .current_dir(FIXTURES)
        .args(["check", file])
        .output()
        .expect("hypajs binary runs")
}

fn stderr_of_failed_check(file: &str) -> String {
    let output = check(file);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    String::from_utf8(output.stderr).expect("stderr is UTF-8")
}

#[test]
fn valid_file_exits_zero_and_prints_nothing() {
    let output = check("valid.js");

    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn syntax_error_exits_one_with_position_on_stderr() {
    assert_eq!(
        stderr_of_failed_check("syntax-error.js"),
        "syntax-error.js:2:11: error: Unexpected token\n"
    );
}

#[test]
fn direct_eval_is_rejected_with_its_position() {
    assert_eq!(
        stderr_of_failed_check("eval.js"),
        "eval.js:2:11: error: `eval` is not supported: all code must be known at build time\n"
    );
}

#[test]
fn new_function_is_rejected_with_its_position() {
    assert_eq!(
        stderr_of_failed_check("new-function.js"),
        "new-function.js:2:3: error: `new Function` is not supported: \
         all code must be known at build time\n"
    );
}

#[test]
fn a_unary_operator_before_an_exponent_is_rejected_with_its_position() {
    assert_eq!(
        stderr_of_failed_check("unary-exponent.js"),
        "unary-exponent.js:2:13: error: A unary expression with the '-' operator cannot be used as the left \
         operand of an exponentiation expression\n"
    );
}

#[test]
fn with_statement_is_rejected_with_its_position() {
    assert_eq!(
        stderr_of_failed_check("with.js"),
        "with.js:2:1: error: `with` statements are not supported\n"
    );
}

#[test]
fn every_unsupported_construct_is_reported_in_source_order() {
    assert_eq!(
        stderr_of_failed_check("several.js"),
        "several.js:1:1: error: `with` statements are not supported\n\
         several.js:2:3: error: `eval` is not supported: all code must be known at build time\n\
         several.js:4:11: error: `new Function` is not supported: \
         all code must be known at build time\n"
    );
}

#[test]
fn missing_file_exits_one() {
    let stderr = stderr_of_failed_check("does-not-exist.js");

    assert!(
        stderr.starts_with("error: cannot read 'does-not-exist.js': "),
        "{stderr}"
    );
}

#[test]
fn check_without_a_file_exits_with_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .arg("check")
        .output()
        .expect("hypajs binary runs");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(stderr.contains("'check' requires a file"), "{stderr}");
}

#[test]
fn deeply_nested_source_is_checked_without_a_crash() {
    const DEPTH: usize = 10_000;
    let file = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("deeply-nested.js");
    let source = format!("{}1{};\n", "(".repeat(DEPTH), ")".repeat(DEPTH));
    std::fs::write(&file, source).expect("test file is written");

    let output = Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .arg("check")
        .arg(&file)
        .output()
        .expect("hypajs binary runs");

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
