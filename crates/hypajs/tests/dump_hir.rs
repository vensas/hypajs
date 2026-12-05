//! Snapshot tests for `hypajs dump-hir`. Each `tests/hir/<name>.js` has an expected `<name>.hir` (the HIR on
//! stdout) or `<name>.stderr` (the errors). Run with `UPDATE_SNAPSHOTS=1` to rewrite the expected files.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const SNAPSHOTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/hir");

fn dump_hir(file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .current_dir(SNAPSHOTS)
        .arg("dump-hir")
        .arg(file)
        .output()
        .expect("hypajs binary runs")
}

fn sources() -> Vec<PathBuf> {
    let mut sources: Vec<PathBuf> = fs::read_dir(SNAPSHOTS)
        .expect("snapshot directory is readable")
        .map(|entry| entry.expect("directory entry is readable").path())
        .filter(|path| path.extension() == Some(OsStr::new("js")))
        .collect();
    sources.sort();
    sources
}

#[test]
fn dump_hir_output_matches_the_snapshots() {
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    let sources = sources();
    assert!(!sources.is_empty(), "no snapshot sources in {SNAPSHOTS}");

    let mut mismatches = Vec::new();
    for source in &sources {
        let file = Path::new(source.file_name().expect("source has a file name"));
        let output = dump_hir(file);
        let (extension, actual) = match output.status.code() {
            Some(0) => ("hir", output.stdout),
            Some(1) => ("stderr", output.stderr),
            code => panic!("{}: unexpected exit code {code:?}", file.display()),
        };
        let actual = String::from_utf8(actual).expect("output is UTF-8");
        let expected_file = source.with_extension(extension);
        let other_file = source.with_extension(if extension == "hir" { "stderr" } else { "hir" });
        if update {
            fs::write(&expected_file, &actual).expect("snapshot is written");
            if other_file.exists() {
                fs::remove_file(&other_file).expect("stale snapshot is removed");
            }
            continue;
        }
        match fs::read_to_string(&expected_file) {
            Ok(expected) if expected == actual => {}
            Ok(expected) => mismatches.push(format!(
                "{}:\n--- expected\n{expected}--- actual\n{actual}",
                expected_file.display()
            )),
            Err(_) => mismatches.push(format!(
                "{} is missing; actual output:\n{actual}",
                expected_file.display()
            )),
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

#[test]
fn dump_hir_output_is_the_same_on_every_run() {
    for source in sources() {
        let first = dump_hir(&source);
        let second = dump_hir(&source);

        assert_eq!(first.stdout, second.stdout, "{}", source.display());
        assert_eq!(first.stderr, second.stderr, "{}", source.display());
    }
}

#[test]
fn deeply_nested_expression_is_lowered_without_a_crash() {
    const DEPTH: usize = 10_000;
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("deeply-nested-hir.js");
    let source = format!(
        "console.log({}1{});\n",
        "-(".repeat(DEPTH),
        ")".repeat(DEPTH)
    );
    fs::write(&file, source).expect("test file is written");

    let output = dump_hir(&file);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert_eq!(stdout.matches("(neg ").count(), DEPTH);
}

#[test]
fn unsupported_construct_in_deeply_nested_code_is_reported_without_a_crash() {
    const DEPTH: usize = 10_000;
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("deeply-nested-unsupported.js");
    let source = format!("{}'a'{};\n", "-(".repeat(DEPTH), ")".repeat(DEPTH));
    fs::write(&file, source).expect("test file is written");

    let output = dump_hir(&file);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(
        stderr.ends_with("error: a string literal is not supported yet\n"),
        "{stderr}"
    );
}
