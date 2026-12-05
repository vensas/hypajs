//! Differential tests against Node: every program in `tests/js/` at the repository root runs with Node and as a
//! binary built by `hypajs build`, and both must print the same stdout and exit with the same code. Node is the
//! oracle, so a program needs no recorded expectations. stderr is not compared: Node prints stack traces.
//!
//! The suite needs `node` on `PATH` (the version in `.node-version`) and clang from the LLVM version `hypajs build`
//! pins (see the README).

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};

const PROGRAMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/js");
const NODE_VERSION: &str = include_str!("../../../.node-version");

fn output_path(name: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("differential");
    fs::create_dir_all(&directory).expect("output directory is created");
    directory.join(name)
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

fn node(program: &Path) -> Command {
    let mut command = Command::new("node");
    command.arg(program);
    command
}

fn describe(status: ExitStatus) -> String {
    status.code().map_or_else(
        || "killed by a signal".to_owned(),
        |code| format!("exit {code}"),
    )
}

fn run(mut command: Command, what: &str) -> Result<Output, String> {
    command.output().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound if what == "node" => format!(
            "cannot run node: {error}; install Node {} (see the README)",
            NODE_VERSION.trim()
        ),
        _ => format!("cannot run {what}: {error}"),
    })
}

/// Builds `program` with hypajs, runs the binary and the program under `node`, and reports any difference.
/// Tests run in parallel, so each names its binaries with its own `test` prefix.
fn compare(test: &str, program: &Path, node: impl Fn(&Path) -> Command) -> Result<(), String> {
    let name = program.file_stem().expect("program has a file name");
    let binary = output_path(&format!("{test}-{}", name.to_string_lossy()));
    let mut build = Command::new(env!("CARGO_BIN_EXE_hypajs"));
    build.arg("build").arg(program).arg("-o").arg(&binary);
    let build = run(build, "hypajs build")?;
    if !build.status.success() || !build.stdout.is_empty() || !build.stderr.is_empty() {
        return Err(format!(
            "{}: hypajs build failed ({}):\n{}{}",
            program.display(),
            describe(build.status),
            String::from_utf8_lossy(&build.stdout),
            String::from_utf8_lossy(&build.stderr)
        ));
    }

    let actual = run(Command::new(&binary), "the built binary")?;
    let expected = run(node(program), "node")?;
    let expected_stdout = String::from_utf8_lossy(&expected.stdout);
    let actual_stdout = String::from_utf8_lossy(&actual.stdout);
    if expected_stdout == actual_stdout && expected.status.code() == actual.status.code() {
        return Ok(());
    }
    Err(format!(
        "{}: hypajs and Node disagree\n--- node ({})\n+++ hypajs ({})\n{}",
        program.display(),
        describe(expected.status),
        describe(actual.status),
        line_diff(&expected_stdout, &actual_stdout)
    ))
}

/// A line diff of `expected` and `actual`: unchanged lines start with a space, lines only in `expected` with `-`
/// and lines only in `actual` with `+`.
fn line_diff(expected: &str, actual: &str) -> String {
    let expected: Vec<&str> = expected.split_inclusive('\n').collect();
    let actual: Vec<&str> = actual.split_inclusive('\n').collect();

    // common[i][j] is the length of the longest common subsequence of expected[i..] and actual[j..].
    let mut common = vec![vec![0usize; actual.len() + 1]; expected.len() + 1];
    for i in (0..expected.len()).rev() {
        for j in (0..actual.len()).rev() {
            common[i][j] = if expected[i] == actual[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }

    let mut diff = String::new();
    let mut push = |marker: char, line: &str| {
        diff.push(marker);
        match line.strip_suffix('\n') {
            Some(line) => diff.push_str(line),
            None => diff.push_str(&format!("{line} (no newline at end)")),
        }
        diff.push('\n');
    };
    let (mut i, mut j) = (0, 0);
    while i < expected.len() || j < actual.len() {
        if i < expected.len() && j < actual.len() && expected[i] == actual[j] {
            push(' ', expected[i]);
            i += 1;
            j += 1;
        } else if j == actual.len() || (i < expected.len() && common[i + 1][j] >= common[i][j + 1])
        {
            push('-', expected[i]);
            i += 1;
        } else {
            push('+', actual[j]);
            j += 1;
        }
    }
    diff
}

fn write_program(name: &str, source: &str) -> PathBuf {
    let path = output_path(name);
    fs::write(&path, source).expect("test program is written");
    path
}

#[test]
fn every_program_in_tests_js_matches_node() {
    let programs = programs();
    assert!(!programs.is_empty(), "no programs in {PROGRAMS}");

    let failures: Vec<String> = programs
        .iter()
        .filter_map(|program| compare("every", program, node).err())
        .collect();

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn tests_js_holds_only_programs() {
    let others: Vec<PathBuf> = fs::read_dir(PROGRAMS)
        .expect("program directory is readable")
        .map(|entry| entry.expect("directory entry is readable").path())
        .filter(|path| path.extension() != Some(OsStr::new("js")))
        .collect();

    assert!(
        others.is_empty(),
        "Node is the oracle, so tests/js holds no expectation files: {others:?}"
    );
}

#[test]
fn a_disagreement_with_node_fails_with_a_diff() {
    let program = write_program("disagreement.js", "console.log(1);\nconsole.log(3);\n");
    let fake_node = |_: &Path| {
        let mut command = Command::new("sh");
        command.args(["-c", "echo 1; echo 2; exit 2"]);
        command
    };

    let report = compare("disagreement", &program, fake_node).expect_err("outputs differ");

    assert_eq!(
        report,
        format!(
            "{}: hypajs and Node disagree\n--- node (exit 2)\n+++ hypajs (exit 0)\n 1\n-2\n+3\n",
            program.display()
        )
    );
}

#[test]
fn a_program_hypajs_cannot_build_fails_with_the_diagnostic() {
    let program = write_program("unbuildable.js", "console.log(typeof 1);\n");
    let node_must_not_run =
        |_: &Path| -> Command { panic!("node runs only after a successful build") };

    let report = compare("unbuildable", &program, node_must_not_run).expect_err("build fails");

    assert_eq!(
        report,
        format!(
            "{0}: hypajs build failed (exit 1):\n{0}: error: `typeof` is not supported yet: it produces a string, \
             and hypajs has no strings yet\n",
            program.display()
        )
    );
}

#[test]
fn a_missing_node_names_the_pinned_version() {
    let program = write_program("missing-node.js", "console.log(1);\n");
    let missing_node = |program: &Path| {
        let mut command = Command::new("/nonexistent/node");
        command.arg(program);
        command
    };

    let report = compare("missing-node", &program, missing_node).expect_err("node is missing");

    assert!(report.starts_with("cannot run node: "), "{report}");
    assert!(
        report.ends_with(&format!(
            "; install Node {} (see the README)",
            NODE_VERSION.trim()
        )),
        "{report}"
    );
}

#[test]
fn line_diff_marks_equal_lines_with_a_space() {
    assert_eq!(line_diff("1\n2\n", "1\n2\n"), " 1\n 2\n");
}

#[test]
fn line_diff_shows_removed_added_and_kept_lines_in_order() {
    assert_eq!(
        line_diff("a\nb\nc\nd\n", "a\nc\nx\nd\n"),
        " a\n-b\n c\n+x\n d\n"
    );
}

#[test]
fn line_diff_names_a_missing_final_newline() {
    assert_eq!(line_diff("1\n", "1"), "-1\n+1 (no newline at end)\n");
}

#[test]
fn line_diff_of_empty_outputs_is_empty() {
    assert_eq!(line_diff("", ""), "");
    assert_eq!(line_diff("", "1\n"), "+1\n");
}
