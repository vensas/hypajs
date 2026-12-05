use std::process::Command;

const WORKSPACE_MANIFEST: &str = include_str!("../../../Cargo.toml");

fn workspace_version() -> &'static str {
    let package_table = WORKSPACE_MANIFEST
        .split("[workspace.package]")
        .nth(1)
        .expect("root Cargo.toml has a [workspace.package] table");
    package_table
        .lines()
        .find_map(|line| line.trim().strip_prefix("version = "))
        .expect("[workspace.package] sets a version")
        .trim_matches('"')
}

#[test]
fn version_flag_prints_workspace_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .arg("--version")
        .output()
        .expect("hypajs binary runs");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("stdout is UTF-8"),
        format!("hypajs {}\n", workspace_version())
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn unknown_argument_exits_with_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_hypajs"))
        .arg("--nope")
        .output()
        .expect("hypajs binary runs");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("stderr is UTF-8");
    assert!(stderr.contains("unexpected argument '--nope'"), "{stderr}");
}
