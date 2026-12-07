//! End-to-end tests for `hypajs build`. The comparison of every program in `tests/js/` with Node is in
//! `differential.rs`; these tests check what Node can't be the oracle for, such as hypajs's own stderr.
//!
//! These tests need clang from the LLVM version `hypajs build` pins (see the README).

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/js");

fn hypajs(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .args(args)
        .output()
        .expect("hypajs binary runs")
}

fn output_path(name: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("build");
    fs::create_dir_all(&directory).expect("output directory is created");
    directory.join(name)
}

/// Builds `source` and runs the binary. Tests run in parallel, so each names its binaries with its own `test` prefix.
fn build_and_run(test: &str, source: &Path) -> Output {
    let name = source.file_stem().expect("source has a file name");
    let binary = output_path(&format!("{test}-{}", name.to_string_lossy()));
    let build = hypajs(&[
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        binary.as_os_str(),
    ]);
    assert_eq!(
        build.status.code(),
        Some(0),
        "{}: hypajs build failed:\n{}",
        source.display(),
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(
        build.stdout.is_empty() && build.stderr.is_empty(),
        "{}: hypajs build printed:\n{}{}",
        source.display(),
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );
    Command::new(&binary).output().expect("built binary runs")
}

#[test]
fn console_log_of_one_plus_two_prints_three() {
    let output = build_and_run("one-plus-two", &Path::new(PROGRAMS).join("one-plus-two.js"));

    assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn a_tdz_access_is_an_uncaught_reference_error() {
    for (program, name) in [
        ("tdz-load.js", "early"),
        ("tdz-store.js", "late"),
        ("tdz-in-loop.js", "inLoop"),
        ("tdz-in-function.js", "limit"),
        ("tdz-store-in-function.js", "late"),
    ] {
        let output = build_and_run("tdz", &Path::new(PROGRAMS).join(program));

        assert_eq!(output.status.code(), Some(1), "{program}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("Uncaught ReferenceError: Cannot access '{name}' before initialization\n"),
            "{program}"
        );
    }
}

fn write_source(name: &str, source: &str) -> PathBuf {
    let path = output_path(name);
    fs::write(&path, source).expect("test source is written");
    path
}

#[test]
fn reading_a_property_of_undefined_is_an_uncaught_type_error() {
    let output = build_and_run(
        "property",
        &Path::new(PROGRAMS).join("property-of-undefined.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught TypeError: Cannot read properties of undefined (reading 'length')\n"
    );
}

#[test]
fn calling_a_value_that_is_not_a_function_is_an_uncaught_type_error() {
    let output = build_and_run(
        "not-a-function",
        &Path::new(PROGRAMS).join("not-a-function.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\nargument evaluated\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught TypeError: x is not a function\n"
    );
}

#[test]
fn iterating_a_value_that_is_not_iterable_is_an_uncaught_type_error() {
    let output = build_and_run(
        "not-iterable",
        &Path::new(PROGRAMS).join("arrays-not-iterable.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught TypeError: o.a is not iterable\n"
    );
}

#[test]
fn an_invalid_array_length_is_an_uncaught_range_error() {
    let output = build_and_run(
        "invalid-length",
        &Path::new(PROGRAMS).join("arrays-invalid-length.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "[ 1, 2 ]\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught RangeError: Invalid array length\n"
    );
}

#[test]
fn calling_a_property_that_is_not_a_function_names_the_property() {
    let output = build_and_run(
        "method-not-a-function",
        &Path::new(PROGRAMS).join("method-not-a-function.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught TypeError: o.a.f is not a function\n"
    );
}

#[test]
fn push_without_an_array_is_an_uncaught_type_error() {
    let output = build_and_run(
        "push-detached",
        &Path::new(PROGRAMS).join("arrays-push-detached.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "before\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught TypeError: Cannot convert undefined or null to object\n"
    );
}

#[test]
fn a_string_beyond_the_maximum_length_is_an_uncaught_range_error() {
    let output = build_and_run("too-long", &Path::new(PROGRAMS).join("string-too-long.js"));

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "268435456\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught RangeError: Invalid string length\n"
    );
}

#[test]
fn build_reports_lowering_errors_like_check() {
    let source = write_source("const-assignment.js", "const limit = 1;\nlimit = 2;\n");
    let binary = output_path("const-assignment");

    let output = hypajs(&[
        OsStr::new("build"),
        source.as_os_str(),
        OsStr::new("-o"),
        binary.as_os_str(),
    ]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!(
            "{}:2:1: error: cannot assign to `limit` because it is a constant\n",
            source.display()
        )
    );
    assert!(!binary.exists());
}

#[test]
fn a_clang_from_another_llvm_version_is_refused() {
    let source = write_source("refused.js", "console.log(1);\n");
    let binary = output_path("refused");

    let output = Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .env("HYPAJS_CLANG", "/bin/echo")
        .args([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            binary.as_os_str(),
        ])
        .output()
        .expect("hypajs binary runs");

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: HYPAJS_CLANG '/bin/echo' is not clang from LLVM 22\n"
    );
}

#[test]
fn a_missing_configured_clang_is_named() {
    let source = write_source("missing-clang.js", "console.log(1);\n");
    let binary = output_path("missing-clang");

    let output = Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .env("HYPAJS_CLANG", "/nonexistent/clang")
        .args([
            OsStr::new("build"),
            source.as_os_str(),
            OsStr::new("-o"),
            binary.as_os_str(),
        ])
        .output()
        .expect("hypajs binary runs");

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with("error: cannot run HYPAJS_CLANG '/nonexistent/clang': "),
        "{stderr}"
    );
}

#[test]
fn an_uncaught_exception_prints_uncaught_and_the_error_and_exits_with_1() {
    let output = build_and_run(
        "uncaught",
        &Path::new(PROGRAMS).join("exceptions-uncaught.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "before\nfinally runs before the uncaught throw\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught TypeError: boom\n"
    );
}

#[test]
fn reading_an_undeclared_variable_is_an_uncaught_reference_error() {
    let output = build_and_run(
        "undeclared",
        &Path::new(PROGRAMS).join("exceptions-undeclared.js"),
    );

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Uncaught ReferenceError: missing is not defined\n"
    );
}

#[test]
fn an_uncaught_value_prints_as_console_log_inspects_it() {
    for (name, source, expected) in [
        ("object", "throw { a: 1 };\n", "Uncaught { a: 1 }\n"),
        ("string", "throw 'text';\n", "Uncaught 'text'\n"),
        ("empty-message", "throw new Error();\n", "Uncaught Error\n"),
        (
            "rethrown",
            "try { null.x; } finally { console.log('cleanup'); }\n",
            "Uncaught TypeError: Cannot read properties of null (reading 'x')\n",
        ),
    ] {
        let source = write_source(&format!("uncaught-{name}.js"), source);
        let output = build_and_run("uncaught-value", &source);

        assert_eq!(output.status.code(), Some(1), "{name}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), expected, "{name}");
    }
}

#[test]
fn deeply_nested_expression_is_built_without_a_crash() {
    const DEPTH: usize = 10_000;
    let source = write_source(
        "deeply-nested.js",
        &format!(
            "console.log({}1{});\n",
            "-(".repeat(DEPTH),
            ")".repeat(DEPTH)
        ),
    );

    let output = build_and_run("deep", &source);

    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n");
    assert_eq!(output.status.code(), Some(0));
}
