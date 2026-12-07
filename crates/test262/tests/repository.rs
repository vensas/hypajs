//! Checks the test262 setup in the repository: the pin, the pass list, the Cargo alias, CI and the README.

use hypajs_test262::{checkout, passlist};

const CI_WORKFLOW: &str = include_str!("../../../.github/workflows/ci.yml");
const README: &str = include_str!("../../../README.md");
const CARGO_CONFIG: &str = include_str!("../../../.cargo/config.toml");
const REVISION: &str = include_str!("../../../tests/test262/revision");
const PASSING: &str = include_str!("../../../tests/test262/passing");

#[test]
fn ci_runs_test262() {
    assert!(
        CI_WORKFLOW
            .lines()
            .any(|line| line.trim() == "- run: cargo test262"),
        "CI lacks `cargo test262`"
    );
}

#[test]
fn test262_is_pinned_to_a_commit() {
    assert!(checkout::parse_revision(REVISION).is_ok());
}

#[test]
fn cargo_test262_runs_the_runner() {
    assert!(
        CARGO_CONFIG
            .lines()
            .any(|line| line.trim() == r#"test262 = "run --quiet -p hypajs-test262 --""#),
        ".cargo/config.toml lacks the test262 alias"
    );
}

#[test]
fn the_pass_list_is_sorted_and_unique() {
    assert_eq!(
        passlist::render(&passlist::parse(PASSING)),
        PASSING,
        "tests/test262/passing differs from what `cargo test262 --update` writes"
    );
}

#[test]
fn readme_documents_running_test262_and_updating_the_pass_list() {
    for command in ["cargo test262", "cargo test262 --update"] {
        assert!(README.contains(command), "README lacks `{command}`");
    }
}
