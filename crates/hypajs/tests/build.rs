//! End-to-end tests for `hypajs build`: each `tests/build/<name>.js` is compiled to a native binary and run. Its
//! stdout must equal `<name>.stdout` and its exit status `<name>.status` (0 without that file). The expected files
//! were recorded with Node.
//!
//! These tests need clang from the LLVM version `hypajs build` pins (see the README).

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const PROGRAMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/build");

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

fn programs() -> Vec<PathBuf> {
    let mut programs: Vec<PathBuf> = fs::read_dir(PROGRAMS)
        .expect("program directory is readable")
        .map(|entry| entry.expect("directory entry is readable").path())
        .filter(|path| path.extension() == Some(OsStr::new("js")))
        .collect();
    programs.sort();
    programs
}

#[test]
fn console_log_of_one_plus_two_prints_three() {
    let output = build_and_run("one-plus-two", &Path::new(PROGRAMS).join("one-plus-two.js"));

    assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn every_program_prints_what_node_prints() {
    let programs = programs();
    assert!(!programs.is_empty(), "no programs in {PROGRAMS}");

    let mut mismatches = Vec::new();
    for program in &programs {
        let output = build_and_run("every", program);
        let expected_stdout =
            fs::read_to_string(program.with_extension("stdout")).expect("expected stdout exists");
        let expected_status = fs::read_to_string(program.with_extension("status"))
            .map_or(0, |status| {
                status.trim().parse().expect("status is a number")
            });
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout != expected_stdout || output.status.code() != Some(expected_status) {
            mismatches.push(format!(
                "{}:\n--- expected (status {expected_status})\n{expected_stdout}--- actual (status {:?})\n{stdout}",
                program.display(),
                output.status.code()
            ));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn a_tdz_access_is_an_uncaught_reference_error() {
    for (program, name) in [("tdz-load.js", "early"), ("tdz-store.js", "late")] {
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
fn typeof_is_rejected_until_strings_exist() {
    let source = write_source("typeof.js", "console.log(typeof 1);\n");
    let binary = output_path("typeof");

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
            "{}: error: `typeof` is not supported yet: it produces a string, and hypajs has no strings yet\n",
            source.display()
        )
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
